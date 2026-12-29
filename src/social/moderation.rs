use crate::base::{AccountId, ComfortError, ComfortResult, PermissionId, RateLimiter};
use crate::permissions::{Permissions, Scope};
use crate::text::TextRules;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SanctionKind {
    Mute,
    /// No trading or gifting.
    TradeRestriction,
    Ban,
}

impl SanctionKind {
    fn permission(self) -> &'static str {
        match self {
            Self::Mute => "moderation.mute",
            Self::TradeRestriction => "moderation.restrict",
            Self::Ban => "moderation.ban",
        }
    }
}

/// Never deleted before its retention ends, so that the history stays auditable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sanction {
    pub id: u64,
    pub target: AccountId,
    pub kind: SanctionKind,
    pub reason: String,
    /// `None` for automatic measures.
    pub by: Option<AccountId>,
    pub at: u64,
    /// `None` is permanent.
    pub until: Option<u64>,
    /// References such as report or security evidence numbers.
    pub evidence: Vec<String>,
    pub revoked: Option<(AccountId, u64, String)>,
}

impl Sanction {
    pub fn is_active(&self, now: u64) -> bool {
        self.revoked.is_none() && self.until.is_none_or(|t| now < t)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub id: u64,
    pub from: AccountId,
    pub about: AccountId,
    pub text: String,
    pub at: u64,
    pub closed: Option<(AccountId, u64)>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Moderation {
    sanctions: BTreeMap<u64, Sanction>,
    reports: BTreeMap<u64, Report>,
    next: u64,
    #[serde(skip, default = "limiter")]
    reporters: RateLimiter<AccountId>,
}

fn limiter() -> RateLimiter<AccountId> {
    RateLimiter::new(3, 10 * 60_000, 100_000).expect("positive limits")
}

impl Default for Moderation {
    fn default() -> Self {
        Self {
            sanctions: BTreeMap::new(),
            reports: BTreeMap::new(),
            next: 0,
            reporters: limiter(),
        }
    }
}

fn allowed(
    permissions: &Permissions,
    actor: AccountId,
    permission: &str,
    now: u64,
) -> ComfortResult<()> {
    permissions.require(
        actor,
        &PermissionId::parse(permission)?,
        &Scope::Global,
        now,
    )
}

impl Moderation {
    /// Active sanction of a kind, for checks at login, chat and trade.
    pub fn active(&self, account: AccountId, kind: SanctionKind, now: u64) -> Option<&Sanction> {
        self.sanctions
            .values()
            .find(|s| s.target == account && s.kind == kind && s.is_active(now))
    }
    pub fn history(
        &self,
        permissions: &Permissions,
        actor: AccountId,
        account: AccountId,
        now: u64,
    ) -> ComfortResult<Vec<&Sanction>> {
        allowed(permissions, actor, "moderation.view", now)?;
        Ok(self
            .sanctions
            .values()
            .filter(|s| s.target == account)
            .collect())
    }
    /// Staff members holding `moderation.immune` can only be sanctioned by the
    /// server itself.
    #[allow(clippy::too_many_arguments)]
    pub fn sanction(
        &mut self,
        permissions: &Permissions,
        actor: Option<AccountId>,
        target: AccountId,
        kind: SanctionKind,
        reason: &str,
        until: Option<u64>,
        evidence: Vec<String>,
        now: u64,
    ) -> ComfortResult<u64> {
        TextRules::line(3, 500).check(reason)?;
        if let Some(actor) = actor {
            allowed(permissions, actor, kind.permission(), now)?;
            let immune = PermissionId::parse("moderation.immune")?;
            if actor == target
                || permissions
                    .inspect(target, &immune, &Scope::Global, now)
                    .allowed()
            {
                return Err(ComfortError::forbidden("cannot sanction this account"));
            }
        }
        if until.is_some_and(|t| t <= now) || evidence.len() > 20 {
            return Err(ComfortError::validation("invalid duration or evidence"));
        }
        self.next += 1;
        let s = Sanction {
            id: self.next,
            target,
            kind,
            reason: reason.into(),
            by: actor,
            at: now,
            until,
            evidence,
            revoked: None,
        };
        self.sanctions.insert(self.next, s);
        Ok(self.next)
    }
    pub fn revoke(
        &mut self,
        permissions: &Permissions,
        actor: AccountId,
        id: u64,
        reason: &str,
        now: u64,
    ) -> ComfortResult<()> {
        TextRules::line(3, 500).check(reason)?;
        let s = self
            .sanctions
            .get_mut(&id)
            .filter(|s| s.is_active(now))
            .ok_or_else(|| ComfortError::not_found("active sanction"))?;
        allowed(permissions, actor, s.kind.permission(), now)?;
        s.revoked = Some((actor, now, reason.into()));
        Ok(())
    }
    /// Ends every active sanction of a kind. Sanctions can overlap, so ending one
    /// of them would leave the account restricted.
    pub fn pardon(
        &mut self,
        permissions: &Permissions,
        actor: AccountId,
        target: AccountId,
        kind: SanctionKind,
        reason: &str,
        now: u64,
    ) -> ComfortResult<usize> {
        let active: Vec<u64> = self
            .sanctions
            .values()
            .filter(|s| s.target == target && s.kind == kind && s.is_active(now))
            .map(|s| s.id)
            .collect();
        if active.is_empty() {
            return Err(ComfortError::not_found("no such restriction"));
        }
        for id in &active {
            self.revoke(permissions, actor, *id, reason, now)?;
        }
        Ok(active.len())
    }

    pub fn report(
        &mut self,
        from: AccountId,
        about: AccountId,
        text: &str,
        now: u64,
    ) -> ComfortResult<u64> {
        TextRules::line(5, 500).check(text)?;
        if from == about {
            return Err(ComfortError::validation("cannot report yourself"));
        }
        if !self.reporters.allow(&from, now) {
            return Err(ComfortError::rate_limited("too many reports"));
        }
        self.next += 1;
        self.reports.insert(
            self.next,
            Report {
                id: self.next,
                from,
                about,
                text: text.into(),
                at: now,
                closed: None,
            },
        );
        Ok(self.next)
    }
    pub fn open_reports(
        &self,
        permissions: &Permissions,
        actor: AccountId,
        now: u64,
    ) -> ComfortResult<Vec<&Report>> {
        allowed(permissions, actor, "moderation.view", now)?;
        Ok(self
            .reports
            .values()
            .filter(|r| r.closed.is_none())
            .collect())
    }
    pub fn close_report(
        &mut self,
        permissions: &Permissions,
        actor: AccountId,
        id: u64,
        now: u64,
    ) -> ComfortResult<()> {
        allowed(permissions, actor, "moderation.view", now)?;
        let r = self
            .reports
            .get_mut(&id)
            .filter(|r| r.closed.is_none())
            .ok_or_else(|| ComfortError::not_found("open report"))?;
        r.closed = Some((actor, now));
        Ok(())
    }

    /// Deletes reports closed and sanctions ended at least this many milliseconds ago.
    /// Open reports and active sanctions always stay.
    pub fn purge(&mut self, now: u64, reports_ms: u64, sanctions_ms: u64) -> usize {
        let before = self.sanctions.len() + self.reports.len();
        let old = |t: u64, keep: u64| now.saturating_sub(t) >= keep;
        self.reports
            .retain(|_, r| !r.closed.is_some_and(|(_, t)| old(t, reports_ms)));
        self.sanctions.retain(|_, s| {
            let ended = s
                .revoked
                .as_ref()
                .map(|r| r.1)
                .or(s.until.filter(|t| *t <= now));
            !ended.is_some_and(|t| old(t, sanctions_ms))
        });
        before - self.sanctions.len() - self.reports.len()
    }
}
