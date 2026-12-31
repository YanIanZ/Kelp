//! Guild cycle contributions, frozen membership, and milestone tracking (R07.03).
use super::groups::{GroupKind, Groups};
use crate::base::{AccountId, ComfortError, ComfortResult, DefId};
use crate::gameplay::Leaderboard;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Guild contribution milestone thresholds within one cycle.
pub const MILESTONES: [u64; 4] = [100, 300, 600, 1000];
/// Maximum number of ledger receipt IDs retained per active cycle for idempotent replay.
pub const MAX_CONTRIB_RECEIPTS: usize = 4_096;

fn default_cycle() -> u64 {
    1
}

/// One guild's accumulated contribution state in the active cycle.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildStanding {
    #[serde(default)]
    pub slug: Option<DefId>,
    pub name: String,
    pub total: u64,
    pub reached_at: u64,
    #[serde(default)]
    pub members: BTreeMap<AccountId, u64>,
    #[serde(default)]
    pub member_at: BTreeMap<AccountId, u64>,
    #[serde(default)]
    pub milestones: u8,
}

impl GuildStanding {
    /// Top contributors inside this guild, using [`Leaderboard`] deterministic tie-breaking.
    pub fn top_contributors(&self, n: usize) -> Vec<(AccountId, u64)> {
        let mut board = Leaderboard::new(GroupKind::Guild.capacity());
        for (&account, &score) in &self.members {
            if score > 0 {
                let at = self.member_at.get(&account).copied().unwrap_or(0);
                board.submit(account, score, at);
            }
        }
        board.top(n)
    }
}

/// Active contribution cycle, keyed by never-reused guild serial IDs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveCycle {
    #[serde(default)]
    pub started_at: u64,
    /// Account -> guild serial locked on the account's first contribution in this cycle.
    #[serde(default)]
    pub frozen: BTreeMap<AccountId, u64>,
    /// Guild serial -> accumulated standing in this cycle.
    #[serde(default)]
    pub guilds: BTreeMap<u64, GuildStanding>,
    /// Ledger receipt IDs already applied to this cycle (prevents duplicate replay on crash recovery).
    #[serde(default)]
    pub receipts: Vec<u64>,
}

/// Result of recording a guild contribution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContributionOutcome {
    pub cycle: u64,
    pub guild_serial: u64,
    pub guild: DefId,
    pub guild_name: String,
    pub total: u64,
    pub member_total: u64,
    pub new_milestones: Vec<u64>,
}

/// Persistent guild contribution and league state (`kelp-guild-league`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildLeague {
    #[serde(default = "default_cycle")]
    pub cycle: u64,
    #[serde(default)]
    pub active: ActiveCycle,
}

impl Default for GuildLeague {
    fn default() -> Self {
        Self {
            cycle: default_cycle(),
            active: ActiveCycle::default(),
        }
    }
}

impl GuildLeague {
    /// Which guild serial `account` is frozen to in the active cycle, if any.
    pub fn frozen_guild(&self, account: AccountId) -> Option<u64> {
        self.active.frozen.get(&account).copied()
    }

    /// Standing of a guild (by its unique serial) in the active cycle.
    pub fn standing(&self, guild_serial: u64) -> Option<&GuildStanding> {
        self.active.guilds.get(&guild_serial)
    }

    /// Active guilds with non-zero points, deterministically ordered by
    /// highest total, earliest timestamp reaching that total, then guild serial.
    pub fn ranked_active(&self) -> Vec<(u64, &GuildStanding)> {
        let mut all: Vec<_> = self
            .active
            .guilds
            .iter()
            .filter(|(_, s)| s.total > 0)
            .map(|(serial, s)| (*serial, s))
            .collect();
        all.sort_by_key(|(serial, s)| (std::cmp::Reverse(s.total), s.reached_at, *serial));
        all
    }

    /// Checks whether `account` may contribute to their current guild in this cycle.
    /// Returns `(guild_serial, guild_slug, guild_name)` when allowed.
    pub fn can_contribute(
        &self,
        groups: &Groups,
        account: AccountId,
    ) -> ComfortResult<(u64, DefId, String)> {
        let (gid, g) = groups
            .of(account, GroupKind::Guild)
            .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
        let serial = g.serial();
        if let Some(locked) = self.active.frozen.get(&account).copied() {
            if locked != serial {
                return Err(ComfortError::conflict(
                    "your contribution membership is locked to another guild for this cycle",
                ));
            }
        }
        Ok((serial, gid.clone(), g.name.clone()))
    }

    /// Records `points` contributed by `account` at `now`.
    /// Freezes the account's guild affiliation for the active cycle on first contribution.
    /// Switching guilds in the same cycle is refused and never double-counts points.
    pub fn record_contribution(
        &mut self,
        groups: &Groups,
        account: AccountId,
        points: u64,
        now: u64,
        receipt: Option<u64>,
    ) -> ComfortResult<ContributionOutcome> {
        if points == 0 {
            return Err(ComfortError::validation("contribution must be positive"));
        }
        let (serial, gid, gname) = self.can_contribute(groups, account)?;
        if let Some(r) = receipt {
            if self.active.receipts.contains(&r) {
                let s = self.active.guilds.get(&serial);
                return Ok(ContributionOutcome {
                    cycle: self.cycle,
                    guild_serial: serial,
                    guild: gid,
                    guild_name: gname,
                    total: s.map_or(0, |s| s.total),
                    member_total: s
                        .and_then(|s| s.members.get(&account).copied())
                        .unwrap_or(0),
                    new_milestones: Vec::new(),
                });
            }
        }
        Ok(self.apply_points(serial, Some(gid), gname, account, points, now, receipt))
    }

    /// Replays a confirmed ledger contribution receipt during startup recovery.
    /// Returns `true` if the receipt was newly applied.
    #[allow(clippy::too_many_arguments)]
    pub fn reconcile_receipt(
        &mut self,
        cycle: u64,
        serial: u64,
        gid: Option<DefId>,
        guild_name: String,
        account: AccountId,
        points: u64,
        at: u64,
        receipt: u64,
    ) -> bool {
        if cycle != self.cycle || points == 0 || self.active.receipts.contains(&receipt) {
            return false;
        }
        if let Some(locked) = self.active.frozen.get(&account).copied() {
            if locked != serial {
                return false;
            }
        }
        self.apply_points(serial, gid, guild_name, account, points, at, Some(receipt));
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_points(
        &mut self,
        serial: u64,
        gid: Option<DefId>,
        guild_name: String,
        account: AccountId,
        points: u64,
        now: u64,
        receipt: Option<u64>,
    ) -> ContributionOutcome {
        if self.active.started_at == 0 {
            self.active.started_at = now;
        }
        self.active.frozen.entry(account).or_insert(serial);
        let standing = self.active.guilds.entry(serial).or_default();
        if let Some(ref slug) = gid {
            standing.slug = Some(slug.clone());
        }
        standing.name = guild_name.clone();
        standing.total = standing.total.saturating_add(points);
        standing.reached_at = now;
        let member_total = standing.members.entry(account).or_insert(0);
        *member_total = member_total.saturating_add(points);
        let member_total = *member_total;
        standing.member_at.insert(account, now);

        let mut new_milestones = Vec::new();
        for (idx, &threshold) in MILESTONES.iter().enumerate() {
            let ordinal = (idx + 1) as u8;
            if standing.total >= threshold && standing.milestones < ordinal {
                standing.milestones = ordinal;
                new_milestones.push(threshold);
            }
        }
        let total = standing.total;

        if let Some(r) = receipt {
            self.active.receipts.push(r);
            if self.active.receipts.len() > MAX_CONTRIB_RECEIPTS {
                let drop = self.active.receipts.len() - MAX_CONTRIB_RECEIPTS;
                self.active.receipts.drain(..drop);
            }
        }

        let slug = gid
            .or_else(|| standing.slug.clone())
            .unwrap_or_else(|| DefId::parse("guild").expect("valid fallback"));
        ContributionOutcome {
            cycle: self.cycle,
            guild_serial: serial,
            guild: slug,
            guild_name,
            total,
            member_total,
            new_milestones,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }
    fn id(s: &str) -> DefId {
        DefId::parse(s).unwrap()
    }

    #[test]
    fn switching_guilds_freezes_membership_and_never_double_counts() {
        let mut groups = Groups::default();
        let g1 = id("reef-one");
        let g2 = id("reef-two");
        groups
            .create(g1.clone(), GroupKind::Guild, "Reef One", who(1))
            .unwrap();
        groups
            .create(g2.clone(), GroupKind::Guild, "Reef Two", who(2))
            .unwrap();
        let s1 = groups.get(&g1).unwrap().serial();
        let s2 = groups.get(&g2).unwrap().serial();
        groups.invite_at(&g1, who(1), who(3), 0, 100).unwrap();
        groups.invite_at(&g2, who(2), who(3), 0, 100).unwrap();
        groups.accept(&g1, who(3), 1).unwrap();

        let mut league = GuildLeague::default();
        // Non-member cannot contribute.
        assert!(league
            .record_contribution(&groups, who(4), 10, 5, None)
            .is_err());
        // Zero points refused.
        assert!(league
            .record_contribution(&groups, who(3), 0, 5, None)
            .is_err());

        // Charlie contributes to Reef One -> membership is frozen to s1 for cycle 1.
        let out = league
            .record_contribution(&groups, who(3), 60, 10, Some(1))
            .unwrap();
        assert_eq!(out.total, 60);
        assert_eq!(out.member_total, 60);
        assert!(out.new_milestones.is_empty());
        assert_eq!(league.frozen_guild(who(3)), Some(s1));

        // Replaying the same ledger receipt does not double-count.
        let replay = league
            .record_contribution(&groups, who(3), 60, 11, Some(1))
            .unwrap();
        assert_eq!(replay.total, 60);
        assert_eq!(replay.member_total, 60);

        // Charlie leaves Reef One and joins Reef Two.
        groups.remove(&g1, who(3), who(3)).unwrap();
        groups.accept(&g2, who(3), 12).unwrap();

        // Attempting to contribute to Reef Two in the same cycle is refused.
        assert!(league
            .record_contribution(&groups, who(3), 50, 15, Some(2))
            .is_err());
        assert!(league.standing(s2).is_none());
        assert_eq!(league.standing(s1).unwrap().total, 60);
    }

    #[test]
    fn milestones_and_top_contributors_are_deterministic() {
        let mut groups = Groups::default();
        let g1 = id("coral");
        groups
            .create(g1.clone(), GroupKind::Guild, "Coral", who(1))
            .unwrap();
        let s1 = groups.get(&g1).unwrap().serial();
        groups.invite_at(&g1, who(1), who(2), 0, 100).unwrap();
        groups.accept(&g1, who(2), 1).unwrap();

        let mut league = GuildLeague::default();
        // Bravo reaches 50 first (t=10), Alpha reaches 50 later (t=20).
        let o1 = league
            .record_contribution(&groups, who(2), 50, 10, None)
            .unwrap();
        assert!(o1.new_milestones.is_empty());
        let o2 = league
            .record_contribution(&groups, who(1), 50, 20, None)
            .unwrap();
        assert_eq!(o2.total, 100);
        assert_eq!(o2.new_milestones, vec![100]);

        // Crossing multiple milestones in one contribution reports all of them once.
        let o3 = league
            .record_contribution(&groups, who(1), 550, 30, None)
            .unwrap();
        assert_eq!(o3.new_milestones, vec![300, 600]);
        assert_eq!(league.standing(s1).unwrap().milestones, 3);

        // Top contributors ordered by score desc, then earliest reached_at.
        let top = league.standing(s1).unwrap().top_contributors(10);
        assert_eq!(top, vec![(who(1), 600), (who(2), 50)]);
    }

    #[test]
    fn reconcile_receipt_is_idempotent_and_respects_cycle() {
        let mut league = GuildLeague::default();
        let g1 = id("tide");
        assert!(league.reconcile_receipt(
            1,
            1,
            Some(g1.clone()),
            "Tide".into(),
            who(1),
            40,
            10,
            99
        ));
        // Duplicate receipt ignored.
        assert!(!league.reconcile_receipt(
            1,
            1,
            Some(g1.clone()),
            "Tide".into(),
            who(1),
            40,
            10,
            99
        ));
        // Wrong cycle ignored.
        assert!(!league.reconcile_receipt(
            2,
            1,
            Some(g1.clone()),
            "Tide".into(),
            who(1),
            40,
            10,
            100
        ));
        // Switching guild serial on replay ignored.
        assert!(!league.reconcile_receipt(
            1,
            2,
            Some(id("other")),
            "Other".into(),
            who(1),
            10,
            12,
            101
        ));
        assert_eq!(league.standing(1).unwrap().total, 40);
    }
}
