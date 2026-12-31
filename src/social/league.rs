//! Guild cycle contributions, frozen membership, milestones, leaderboard,
//! idempotent cycle settlement, and reward claim eligibility (R07.03–R07.04).
use super::groups::{GroupKind, Groups};
use crate::base::{AccountId, ComfortError, ComfortResult, DefId};
use crate::gameplay::Leaderboard;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Guild contribution milestone thresholds within one cycle.
pub const MILESTONES: [u64; 4] = [100, 1_000, 5_000, 20_000];
/// Minimum cycle points a member must contribute to be eligible for settled cycle rewards.
pub const MIN_CLAIM_POINTS: u64 = 100;
/// Points a guild needs before its place is worth gems. Otherwise a guild of one could end a
/// quiet cycle first with a handful of dirt.
pub const MIN_GUILD_POINTS: u64 = 1_000;
/// Receipts that are remembered one by one. Older ones are all below [`ActiveCycle::floor`].
pub const MAX_CONTRIB_RECEIPTS: usize = 4_096;
/// Maximum number of settled cycles kept in history.
pub const MAX_SETTLED_CYCLES: usize = 12;
/// Maximum number of ranked guilds stored per settled cycle.
pub const MAX_LEADERBOARD_ENTRIES: usize = 100;

fn default_cycle() -> u64 {
    1
}

/// Deterministic gem reward per eligible member for a guild's final rank (1-based).
pub const fn rank_gems(rank: usize) -> u64 {
    match rank {
        1 => 500,
        2 => 300,
        3 => 150,
        4..=10 => 50,
        _ => 0,
    }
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
    /// Ledger receipts that are counted, also those of earlier cycles. Receipts get rising
    /// numbers, so after the last [`MAX_CONTRIB_RECEIPTS`] one number is enough for the rest.
    #[serde(default)]
    pub receipts: BTreeSet<u64>,
    /// Every receipt up to this one is counted.
    #[serde(default)]
    pub floor: u64,
}

/// One guild's frozen final placement in a settled cycle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankedGuild {
    pub rank: usize,
    pub serial: u64,
    #[serde(default)]
    pub slug: Option<DefId>,
    pub name: String,
    pub total: u64,
    pub reached_at: u64,
    pub gems: u64,
    /// Accounts eligible to claim this guild's cycle reward (frozen to this guild with >= MIN_CLAIM_POINTS).
    #[serde(default)]
    pub eligible: BTreeSet<AccountId>,
}

/// Frozen, immutable results of a settled cycle, plus claim tracking.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettledCycle {
    pub cycle: u64,
    pub settled_at: u64,
    #[serde(default)]
    pub board: Vec<RankedGuild>,
    #[serde(default)]
    pub claimed: BTreeSet<AccountId>,
}

impl SettledCycle {
    /// Returns `(rank, guild_name, gems)` if `account` is eligible to claim a reward
    /// from this settled cycle (whether or not they have already claimed it).
    pub fn reward_for(&self, account: AccountId) -> Option<(usize, &str, u64)> {
        self.board.iter().find_map(|g| {
            (g.gems > 0 && g.eligible.contains(&account)).then_some((
                g.rank,
                g.name.as_str(),
                g.gems,
            ))
        })
    }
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
    #[serde(default)]
    pub settled: BTreeMap<u64, SettledCycle>,
}

impl Default for GuildLeague {
    fn default() -> Self {
        Self {
            cycle: default_cycle(),
            active: ActiveCycle::default(),
            settled: BTreeMap::new(),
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

    /// Settled results for a specific past cycle, if stored.
    pub fn settled_cycle(&self, cycle: u64) -> Option<&SettledCycle> {
        self.settled.get(&cycle)
    }

    /// Most recently settled cycle, if any.
    pub fn latest_settled(&self) -> Option<&SettledCycle> {
        self.settled.values().next_back()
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

    /// Settles `cycle` idempotently.
    ///
    /// - If `cycle` is already settled, returns the existing frozen `SettledCycle` without
    ///   changing state or advancing `self.cycle`.
    /// - If `cycle == self.cycle`, freezes rankings and eligible contributors (`>= MIN_CLAIM_POINTS`
    ///   and frozen to that guild), records the `SettledCycle`, advances `self.cycle`, and starts
    ///   a fresh `ActiveCycle`.
    /// - Otherwise returns a conflict error.
    pub fn settle_cycle(&mut self, cycle: u64, now: u64) -> ComfortResult<(SettledCycle, bool)> {
        if let Some(existing) = self.settled.get(&cycle) {
            return Ok((existing.clone(), false));
        }
        if cycle != self.cycle {
            return Err(ComfortError::conflict(format!(
                "cycle #{cycle} is not the active cycle (active is #{})",
                self.cycle
            )));
        }
        let ranked = self.ranked_active();
        let mut board = Vec::with_capacity(ranked.len().min(MAX_LEADERBOARD_ENTRIES));
        for (idx, (serial, standing)) in
            ranked.into_iter().take(MAX_LEADERBOARD_ENTRIES).enumerate()
        {
            let rank = idx + 1;
            let gems = match standing.total >= MIN_GUILD_POINTS {
                true => rank_gems(rank),
                false => 0,
            };
            let eligible: BTreeSet<AccountId> = standing
                .members
                .iter()
                .filter(|(&acct, &pts)| {
                    pts >= MIN_CLAIM_POINTS && self.active.frozen.get(&acct) == Some(&serial)
                })
                .map(|(&acct, _)| acct)
                .collect();
            board.push(RankedGuild {
                rank,
                serial,
                slug: standing.slug.clone(),
                name: standing.name.clone(),
                total: standing.total,
                reached_at: standing.reached_at,
                gems,
                eligible,
            });
        }
        let settled = SettledCycle {
            cycle,
            settled_at: now,
            board,
            claimed: BTreeSet::new(),
        };
        self.settled.insert(cycle, settled.clone());
        while self.settled.len() > MAX_SETTLED_CYCLES {
            if let Some(&oldest) = self.settled.keys().next() {
                self.settled.remove(&oldest);
            }
        }
        self.cycle = self.cycle.saturating_add(1);
        self.active = ActiveCycle {
            started_at: now,
            // The ledger still has the contributions of this cycle.
            receipts: std::mem::take(&mut self.active.receipts),
            floor: self.active.floor,
            ..ActiveCycle::default()
        };
        Ok((settled, true))
    }

    /// Lists all unclaimed settled rewards for `account`, newest cycle first:
    /// `(cycle, rank, guild_name, gems)`.
    pub fn unclaimed_for(&self, account: AccountId) -> Vec<(u64, usize, String, u64)> {
        self.settled
            .values()
            .rev()
            .filter(|s| !s.claimed.contains(&account))
            .filter_map(|s| {
                s.reward_for(account)
                    .map(|(rank, name, gems)| (s.cycle, rank, name.to_owned(), gems))
            })
            .collect()
    }

    /// Validates whether `account` may claim a settled cycle reward.
    /// When `cycle` is `None`, picks the most recent settled cycle where `account` has an
    /// unclaimed reward. Returns `(cycle, gems, rank, guild_name)`.
    pub fn claimable(
        &self,
        account: AccountId,
        cycle: Option<u64>,
    ) -> ComfortResult<(u64, u64, usize, String)> {
        let target_cycle = match cycle {
            Some(c) => c,
            None => self
                .unclaimed_for(account)
                .first()
                .map(|(c, ..)| *c)
                .ok_or_else(|| {
                    ComfortError::not_found("you have no unclaimed guild cycle rewards")
                })?,
        };
        let settled = self.settled.get(&target_cycle).ok_or_else(|| {
            ComfortError::not_found(format!("cycle #{target_cycle} has not been settled"))
        })?;
        if settled.claimed.contains(&account) {
            return Err(ComfortError::conflict(format!(
                "you have already claimed your reward for Cycle #{target_cycle}"
            )));
        }
        let Some((rank, name, gems)) = settled.reward_for(account) else {
            return Err(ComfortError::forbidden(format!(
                "you are not eligible for a reward in Cycle #{target_cycle}"
            )));
        };
        Ok((target_cycle, gems, rank, name.to_owned()))
    }

    /// Marks `account` as having claimed their reward for `cycle` (idempotent).
    pub fn mark_claimed(&mut self, cycle: u64, account: AccountId) -> bool {
        self.settled
            .get_mut(&cycle)
            .is_some_and(|s| s.claimed.insert(account))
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
            if self.has_counted(r) {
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

    /// Whether a contribution in the ledger is counted already.
    pub fn has_counted(&self, receipt: u64) -> bool {
        receipt <= self.active.floor || self.active.receipts.contains(&receipt)
    }

    /// Fixes the guild of somebody who is about to contribute, so that a change of guilds
    /// before it is stored cannot make them score for two.
    pub fn freeze(&mut self, account: AccountId, serial: u64) {
        self.active.frozen.entry(account).or_insert(serial);
    }

    /// Counts a contribution that is in the ledger, once. It goes to the guild that is on the
    /// receipt, wherever the player is by now, and to the cycle that runs: one that was on its
    /// way when a cycle ended counts for the next. Nothing if it was counted before.
    #[allow(clippy::too_many_arguments)]
    pub fn reconcile_receipt(
        &mut self,
        serial: u64,
        gid: Option<DefId>,
        guild_name: String,
        account: AccountId,
        points: u64,
        at: u64,
        receipt: u64,
    ) -> Option<ContributionOutcome> {
        if points == 0 || self.has_counted(receipt) {
            return None;
        }
        Some(self.apply_points(serial, gid, guild_name, account, points, at, Some(receipt)))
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
            self.active.receipts.insert(r);
            while self.active.receipts.len() > MAX_CONTRIB_RECEIPTS {
                self.active.floor = self.active.receipts.pop_first().unwrap_or(0);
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
        assert!(league
            .record_contribution(&groups, who(4), 10, 5, None)
            .is_err());
        assert!(league
            .record_contribution(&groups, who(3), 0, 5, None)
            .is_err());

        let out = league
            .record_contribution(&groups, who(3), 60, 10, Some(1))
            .unwrap();
        assert_eq!(out.total, 60);
        assert_eq!(out.member_total, 60);
        assert!(out.new_milestones.is_empty());
        assert_eq!(league.frozen_guild(who(3)), Some(s1));

        let replay = league
            .record_contribution(&groups, who(3), 60, 11, Some(1))
            .unwrap();
        assert_eq!(replay.total, 60);
        assert_eq!(replay.member_total, 60);

        groups.remove(&g1, who(3), who(3)).unwrap();
        groups.accept(&g2, who(3), 12).unwrap();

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
        let o1 = league
            .record_contribution(&groups, who(2), 50, 10, None)
            .unwrap();
        assert!(o1.new_milestones.is_empty());
        let o2 = league
            .record_contribution(&groups, who(1), 50, 20, None)
            .unwrap();
        assert_eq!(o2.total, 100);
        assert_eq!(o2.new_milestones, vec![100]);

        let o3 = league
            .record_contribution(&groups, who(1), 5_500, 30, None)
            .unwrap();
        assert_eq!(o3.new_milestones, vec![1_000, 5_000]);
        assert_eq!(league.standing(s1).unwrap().milestones, 3);

        let top = league.standing(s1).unwrap().top_contributors(10);
        assert_eq!(top, vec![(who(1), 5_550), (who(2), 50)]);
    }

    #[test]
    fn a_receipt_counts_once_for_the_guild_and_whoever_is_on_it() {
        let mut league = GuildLeague::default();
        let count = |league: &mut GuildLeague, serial, receipt| {
            let name = format!("Guild {serial}");
            let done = league.reconcile_receipt(serial, None, name, who(1), 40, 10, receipt);
            done.map(|d| d.total)
        };
        assert_eq!(count(&mut league, 1, 99), Some(40));
        assert_eq!(count(&mut league, 1, 99), None);
        // The items are gone, so the guild gets its points, and not the one the player is in now.
        assert_eq!(count(&mut league, 2, 101), Some(40));
        assert_eq!(league.frozen_guild(who(1)), Some(1));
        // Lower numbers may still arrive, and count as well.
        assert_eq!(count(&mut league, 1, 100), Some(80));
        // What was on its way when the cycle ended counts for the next, and nothing twice.
        league.settle_cycle(1, 50).unwrap();
        for old in [99, 100, 101] {
            assert_eq!(count(&mut league, 1, old), None);
        }
        assert_eq!(count(&mut league, 1, 102), Some(40));
    }

    #[test]
    fn a_restart_after_a_busy_cycle_counts_nothing_twice() {
        let mut league = GuildLeague::default();
        let last = MAX_CONTRIB_RECEIPTS as u64 + 100;
        let count = |league: &mut GuildLeague, r| {
            league.reconcile_receipt(1, None, "Tide".into(), who(1), 10, r, r)
        };
        for r in 1..=last {
            assert!(count(&mut league, r).is_some());
        }
        assert_eq!(league.active.receipts.len(), MAX_CONTRIB_RECEIPTS);
        for _ in 0..2 {
            let stored = serde_json::to_vec(&league).unwrap();
            league = serde_json::from_slice(&stored).unwrap();
            assert!((1..=last).all(|r| count(&mut league, r).is_none()));
        }
        assert_eq!(league.standing(1).unwrap().total, last * 10);
        assert!(count(&mut league, last + 1).is_some());
    }

    #[test]
    fn settlement_is_idempotent_deterministic_on_ties_and_enforces_eligibility() {
        let mut groups = Groups::default();
        let g1 = id("alpha-reef");
        let g2 = id("beta-reef");
        groups
            .create(g1.clone(), GroupKind::Guild, "Alpha Reef", who(1))
            .unwrap();
        groups
            .create(g2.clone(), GroupKind::Guild, "Beta Reef", who(2))
            .unwrap();
        // Member 3 joins Alpha Reef but contributes below MIN_CLAIM_POINTS (50 < 100).
        // Member 4 joins Alpha Reef and contributes 0.
        groups.invite_at(&g1, who(1), who(3), 0, 100).unwrap();
        groups.accept(&g1, who(3), 1).unwrap();
        groups.invite_at(&g1, who(1), who(4), 0, 100).unwrap();
        groups.accept(&g1, who(4), 1).unwrap();

        let mut league = GuildLeague::default();
        // Beta Reef reaches 1,000 first (t=10).
        league
            .record_contribution(&groups, who(2), 1_000, 10, None)
            .unwrap();
        // Alpha Reef reaches 1,000 later (t=20): who(1)=950, who(3)=50.
        league
            .record_contribution(&groups, who(1), 950, 15, None)
            .unwrap();
        league
            .record_contribution(&groups, who(3), 50, 20, None)
            .unwrap();

        // Settle Cycle #1.
        let (first, fresh) = league.settle_cycle(1, 50).unwrap();
        assert!(fresh);
        assert_eq!(league.cycle, 2);
        assert_eq!(first.board.len(), 2);
        // Deterministic tie-breaker: Beta Reef reached 1,000 at t=10 < Alpha Reef at t=20.
        assert_eq!(first.board[0].name, "Beta Reef");
        assert_eq!(first.board[0].rank, 1);
        assert_eq!(first.board[0].gems, 500);
        assert_eq!(first.board[1].name, "Alpha Reef");
        assert_eq!(first.board[1].rank, 2);
        assert_eq!(first.board[1].gems, 300);

        // Running settlement a second time for Cycle #1 returns identical result and does not advance cycle.
        let (second, fresh2) = league.settle_cycle(1, 99).unwrap();
        assert!(!fresh2);
        assert_eq!(first, second);
        assert_eq!(league.cycle, 2);

        // Eligibility checks:
        // who(2) eligible for 500 gems (Rank 1).
        assert_eq!(
            league.claimable(who(2), Some(1)).unwrap(),
            (1, 500, 1, "Beta Reef".into())
        );
        // who(1) eligible for 300 gems (Rank 2).
        assert_eq!(
            league.claimable(who(1), None).unwrap(),
            (1, 300, 2, "Alpha Reef".into())
        );
        // who(3) contributed only 5 pts (< MIN_CLAIM_POINTS) -> ineligible.
        assert!(league.claimable(who(3), Some(1)).is_err());
        // who(4) contributed 0 pts -> ineligible.
        assert!(league.claimable(who(4), Some(1)).is_err());

        // Marking claimed prevents claiming again.
        assert!(league.mark_claimed(1, who(2)));
        assert!(!league.mark_claimed(1, who(2)));
        assert!(league.claimable(who(2), Some(1)).is_err());
    }
}
