//! Game-specific checks with evidence. Transport abuse and movement speed are
//! handled by Comfort's Shield and Integrity engines and not repeated here.
use crate::base::{AccountId, ComfortError, ComfortResult, RateLimiter, Ring, TilePos, Vec2};
use crate::economy::Economy;
use crate::worlds::{navigation, World};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    Reach,
    Frequency,
    WorldAccess,
    TileRights,
    /// Answer to a dialog that was not offered.
    DialogForgery,
    /// Entity inside solid terrain after an accepted move.
    Position,
}

impl Rule {
    /// Name for the qa watch line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Reach => "Reach",
            Self::Frequency => "Frequency",
            Self::WorldAccess => "WorldAccess",
            Self::TileRights => "TileRights",
            Self::DialogForgery => "DialogForgery",
            Self::Position => "Position",
        }
    }
    /// Contribution to an account's score. Lag alone can trigger the low ones.
    fn weight(self) -> u32 {
        match self {
            Self::Frequency => 1,
            // Every client lets its player punch what belongs to others.
            Self::TileRights => 0,
            Self::Reach | Self::WorldAccess => 3,
            Self::Position => 5,
            Self::DialogForgery => 10,
        }
    }
}

/// What a check found. Kept for review and never contains message text.
#[derive(Clone, Debug, PartialEq)]
pub struct Evidence {
    pub id: u64,
    pub at: u64,
    pub account: AccountId,
    pub rule: Rule,
    pub detail: String,
    /// Whether the action was stopped.
    pub enforced: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Record findings but let the action continue to its regular validation.
    Observe,
    Enforce,
}

/// Policy layer in front of world interactions.
///
/// Observe mode exists to measure false positives of heuristics. It never
/// disables ownership, permission or balance checks, because those are enforced
/// again by the commit of the change itself.
pub struct Guard {
    mode: Mode,
    range: f32,
    actions: RateLimiter<AccountId>,
    evidence: Ring<Evidence>,
    scores: BTreeMap<AccountId, (u32, u64)>,
    /// When the last watch line was written for an account.
    watched: BTreeMap<AccountId, u64>,
    next: u64,
}

/// Score above which a watch line is written.
pub const WATCH_SCORE: u32 = 60;
/// Least time between two watch lines for one account.
pub const WATCH_EVERY_MS: u64 = 600_000;

const DECAY_MS: u64 = 10_000;

impl Guard {
    /// Allows `burst` actions at once and one more every `refill_ms`.
    pub fn new(mode: Mode, range: f32, burst: u32, refill_ms: u64) -> ComfortResult<Self> {
        if !(1.0..=32.0).contains(&range) {
            return Err(ComfortError::config(
                "interaction range must be 1 to 32 tiles",
            ));
        }
        Ok(Self {
            mode,
            range,
            actions: RateLimiter::new(burst, refill_ms, 100_000)?,
            evidence: Ring::new(4096),
            scores: BTreeMap::new(),
            watched: BTreeMap::new(),
            next: 0,
        })
    }
    pub fn evidence(&self) -> &Ring<Evidence> {
        &self.evidence
    }
    /// Recent findings, weighted. One point is forgiven every ten seconds.
    pub fn score(&self, account: AccountId, now: u64) -> u32 {
        self.scores.get(&account).map_or(0, |(s, t)| {
            s.saturating_sub((now.saturating_sub(*t) / DECAY_MS) as u32)
        })
    }

    /// Writes a watch line to stderr once per account per ten minutes while the
    /// score is above the limit. Never contains a name or message text.
    pub fn watch(&mut self, account: AccountId, now: u64) {
        let score = self.score(account, now);
        if score <= WATCH_SCORE {
            return;
        }
        let due = self
            .watched
            .get(&account)
            .is_none_or(|t| now.saturating_sub(*t) >= WATCH_EVERY_MS);
        if !due {
            return;
        }
        if self.watched.len() >= 100_000 {
            self.watched.clear();
        }
        self.watched.insert(account, now);
        let rule = self
            .evidence
            .iter()
            .rev()
            .find(|e| e.account == account && e.rule.weight() > 0)
            .map_or("Reach", |e| e.rule.name());
        eprintln!("{}", watch_line(account, score, rule));
    }

    /// Records a finding. Returns an error in enforce mode.
    pub fn flag(
        &mut self,
        account: AccountId,
        rule: Rule,
        detail: String,
        now: u64,
    ) -> ComfortResult<()> {
        let enforced = self.mode == Mode::Enforce;
        self.next += 1;
        self.evidence.push(Evidence {
            id: self.next,
            at: now,
            account,
            rule,
            detail,
            enforced,
        });
        let score = self.score(account, now).saturating_add(rule.weight());
        if self.scores.len() >= 100_000 {
            self.scores
                .retain(|_, (s, t)| u64::from(*s) * DECAY_MS > now.saturating_sub(*t));
        }
        self.scores.insert(account, (score, now));
        match (enforced, rule) {
            (false, _) => Ok(()),
            (true, Rule::Frequency) => Err(ComfortError::rate_limited("too many actions")),
            (true, _) => Err(ComfortError::forbidden("action rejected")),
        }
    }

    /// Checks that a player may act on a tile from their authoritative position.
    pub fn check_tile_action(
        &mut self,
        world: &World,
        account: AccountId,
        from: Vec2,
        at: TilePos,
        now: u64,
    ) -> ComfortResult<()> {
        if !self.actions.allow(&account, now) {
            self.flag(account, Rule::Frequency, "tile action".into(), now)?;
        }
        if world.access_at(account, at) == crate::permissions::Access::None {
            self.flag(account, Rule::WorldAccess, format!("{}", world.id()), now)?;
        }
        if !navigation::can_reach(world.grid(), from, at, self.range) {
            let detail = format!(
                "{} ({:.1},{:.1}) to ({},{})",
                world.id(),
                from.x,
                from.y,
                at.x,
                at.y
            );
            self.flag(account, Rule::Reach, detail, now)?;
        }
        Ok(())
    }
    /// Classifies rejected dialog answers. Late or repeated ones are normal.
    pub fn check_dialog(
        &mut self,
        account: AccountId,
        rejection: &crate::dialogs::Rejection,
        now: u64,
    ) -> ComfortResult<()> {
        use crate::dialogs::Rejection as R;
        match rejection {
            R::UnknownAction => self.flag(
                account,
                Rule::DialogForgery,
                "action not offered".into(),
                now,
            ),
            R::Invalid(errors) if errors.values().any(|e| e == "unexpected field") => self.flag(
                account,
                Rule::DialogForgery,
                "field not offered".into(),
                now,
            ),
            _ => Ok(()),
        }
    }
}

/// One line of stderr for a score above the limit: JSON, a number for the account,
/// and no name or message text.
pub fn watch_line(account: AccountId, score: u32, rule: &str) -> String {
    format!(
        "qa watch {{\"account\":{},\"score\":{},\"rule\":\"{}\"}}",
        account.get(),
        score,
        rule
    )
}

/// Economy invariants that must hold at all times. Run periodically and after
/// recovery. Any result is a bug or tampering, never a player error.
pub fn audit_economy(economy: &Economy, catalog: &crate::items::ItemCatalog) -> Vec<String> {
    let mut problems: Vec<_> = economy
        .wallets()
        .reconcile()
        .iter()
        .map(|c| format!("{c} balances do not match the issued total"))
        .collect();
    problems.extend(
        economy
            .containers()
            .validate(catalog)
            .err()
            .map(|e| e.message().to_owned()),
    );
    problems
}
