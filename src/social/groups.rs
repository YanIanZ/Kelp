use crate::base::{AccountId, ComfortError, ComfortResult, ContainerId, DefId};
use crate::text::TextRules;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// Maximum number of permanent guilds stored on one server.
pub const MAX_GUILDS: usize = 256;
/// Maximum number of vault audit entries kept per guild.
pub const MAX_VAULT_LOG: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKind {
    /// Temporary, up to 8 players.
    Party,
    /// Permanent, up to 100 players.
    Guild,
}

impl GroupKind {
    pub fn capacity(self) -> usize {
        match self {
            Self::Party => 8,
            Self::Guild => 100,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rank {
    Member,
    Officer,
    Leader,
}

impl Rank {
    pub fn name(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Officer => "officer",
            Self::Leader => "leader",
        }
    }
}

fn default_withdraw_rank() -> Rank {
    Rank::Officer
}

/// One confirmed movement in or out of a guild vault, linked to its ledger receipt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultEntry {
    pub receipt: u64,
    pub actor: AccountId,
    pub deposit: bool,
    pub item: u32,
    pub count: u32,
    pub at: u64,
}

/// Always has exactly one leader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    /// Never-reused monotonic identifier assigned when the group is created.
    #[serde(default)]
    serial: u64,
    pub name: String,
    pub kind: GroupKind,
    members: BTreeMap<AccountId, Rank>,
    /// Invited account and expiry.
    #[serde(default)]
    invites: BTreeMap<AccountId, u64>,
    /// Ledger container holding the guild vault, created lazily on first deposit.
    #[serde(default)]
    vault: Option<ContainerId>,
    /// Minimum rank allowed to withdraw from the guild vault.
    #[serde(default = "default_withdraw_rank")]
    vault_withdraw_rank: Rank,
    /// Bounded audit log of vault deposits and withdrawals with ledger receipt IDs.
    #[serde(default)]
    vault_log: Vec<VaultEntry>,
}

impl Group {
    pub fn serial(&self) -> u64 {
        self.serial
    }
    pub fn members(&self) -> &BTreeMap<AccountId, Rank> {
        &self.members
    }
    pub fn invites(&self) -> &BTreeMap<AccountId, u64> {
        &self.invites
    }
    pub fn vault(&self) -> Option<ContainerId> {
        self.vault
    }
    pub fn vault_withdraw_rank(&self) -> Rank {
        self.vault_withdraw_rank
    }
    pub fn vault_log(&self) -> &[VaultEntry] {
        &self.vault_log
    }
    pub fn rank_of(&self, account: AccountId) -> Option<Rank> {
        self.members.get(&account).copied()
    }
    pub fn leader(&self) -> Option<AccountId> {
        self.members
            .iter()
            .find_map(|(id, rank)| (*rank == Rank::Leader).then_some(*id))
    }
    pub fn can_deposit(&self, account: AccountId) -> ComfortResult<()> {
        self.rank(account)?;
        Ok(())
    }
    pub fn can_withdraw(&self, account: AccountId) -> ComfortResult<()> {
        let rank = self.rank(account)?;
        if rank < self.vault_withdraw_rank {
            return Err(ComfortError::forbidden(format!(
                "only {} or higher can withdraw from the vault",
                self.vault_withdraw_rank.name()
            )));
        }
        Ok(())
    }
    pub fn prune_invites(&mut self, now: u64) {
        self.invites.retain(|_, until| now < *until);
    }
    fn rank(&self, account: AccountId) -> ComfortResult<Rank> {
        self.members
            .get(&account)
            .copied()
            .ok_or_else(|| ComfortError::forbidden("not a member"))
    }
}

/// An account belongs to at most one group of each kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Groups {
    next_serial: u64,
    groups: BTreeMap<DefId, Group>,
}

impl Default for Groups {
    fn default() -> Self {
        Self {
            next_serial: 1,
            groups: BTreeMap::new(),
        }
    }
}

impl<'de> Deserialize<'de> for Groups {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Groups;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a groups map or versioned groups object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut stored_next = 0u64;
                let mut groups = BTreeMap::new();
                while let Some(key) = map.next_key::<String>()? {
                    if key == "next_serial" {
                        stored_next = map.next_value()?;
                    } else if key == "groups" {
                        let inner: BTreeMap<DefId, Group> = map.next_value()?;
                        groups.extend(inner);
                    } else {
                        let id = DefId::parse(&key).map_err(serde::de::Error::custom)?;
                        let group: Group = map.next_value()?;
                        groups.insert(id, group);
                    }
                }
                let max_serial = groups.values().map(|g| g.serial).max().unwrap_or(0);
                let mut next = stored_next.max(max_serial.saturating_add(1)).max(1);
                for g in groups.values_mut() {
                    if g.serial == 0 {
                        g.serial = next;
                        next = next.saturating_add(1);
                    }
                }
                Ok(Groups {
                    next_serial: next,
                    groups,
                })
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

impl Groups {
    /// Builds a valid slug from a group display name.
    pub fn slug_for(name: &str) -> ComfortResult<DefId> {
        let mut slug = String::new();
        let mut dash = false;
        for ch in name.chars() {
            if ch.is_ascii_alphanumeric() {
                slug.push(ch.to_ascii_lowercase());
                dash = false;
            } else if !slug.is_empty() && !dash {
                slug.push('-');
                dash = true;
            }
        }
        while slug.ends_with('-') {
            slug.pop();
        }
        if slug.len() < 2 {
            return Err(ComfortError::validation(
                "name must contain at least two letters or numbers",
            ));
        }
        if slug.len() > 32 {
            slug.truncate(32);
            while slug.ends_with('-') {
                slug.pop();
            }
        }
        DefId::parse(&slug)
    }

    pub fn get(&self, id: &DefId) -> ComfortResult<&Group> {
        self.groups
            .get(id)
            .ok_or_else(|| ComfortError::not_found(format!("group {id}")))
    }
    fn edit(&mut self, id: &DefId) -> ComfortResult<&mut Group> {
        self.groups
            .get_mut(id)
            .ok_or_else(|| ComfortError::not_found(format!("group {id}")))
    }
    pub fn find_by_serial(&self, serial: u64) -> Option<(&DefId, &Group)> {
        self.groups.iter().find(|(_, g)| g.serial == serial)
    }
    pub fn of(&self, account: AccountId, kind: GroupKind) -> Option<(&DefId, &Group)> {
        self.groups
            .iter()
            .find(|(_, g)| g.kind == kind && g.members.contains_key(&account))
    }
    pub fn list(&self, kind: GroupKind) -> Vec<(&DefId, &Group)> {
        self.groups.iter().filter(|(_, g)| g.kind == kind).collect()
    }
    pub fn invites_for(
        &self,
        account: AccountId,
        kind: GroupKind,
        now: u64,
    ) -> Vec<(&DefId, &Group, u64)> {
        self.groups
            .iter()
            .filter_map(|(id, g)| {
                if g.kind != kind {
                    return None;
                }
                let until = *g.invites.get(&account)?;
                (now < until).then_some((id, g, until))
            })
            .collect()
    }
    pub fn create(
        &mut self,
        id: DefId,
        kind: GroupKind,
        name: &str,
        leader: AccountId,
    ) -> ComfortResult<()> {
        TextRules::line(2, 32).check(name)?;
        if kind == GroupKind::Guild
            && self
                .groups
                .values()
                .filter(|g| g.kind == GroupKind::Guild)
                .count()
                >= MAX_GUILDS
        {
            return Err(ComfortError::limit_exceeded("too many guilds"));
        }
        let taken = self
            .groups
            .values()
            .any(|g| g.kind == kind && g.name.eq_ignore_ascii_case(name));
        if self.groups.contains_key(&id) || taken || self.of(leader, kind).is_some() {
            return Err(ComfortError::conflict(
                "group exists or you are already in one",
            ));
        }
        let serial = self.next_serial.max(1);
        self.next_serial = serial.saturating_add(1);
        let members = BTreeMap::from([(leader, Rank::Leader)]);
        self.groups.insert(
            id,
            Group {
                serial,
                name: name.into(),
                kind,
                members,
                invites: BTreeMap::new(),
                vault: None,
                vault_withdraw_rank: default_withdraw_rank(),
                vault_log: Vec::new(),
            },
        );
        Ok(())
    }
    pub fn invite(
        &mut self,
        id: &DefId,
        actor: AccountId,
        target: AccountId,
        expires_at: u64,
    ) -> ComfortResult<()> {
        let g = self.edit(id)?;
        if g.rank(actor)? < Rank::Officer {
            return Err(ComfortError::forbidden("only officers can invite"));
        }
        if g.members.contains_key(&target) || g.invites.len() >= g.kind.capacity() {
            return Err(ComfortError::conflict("cannot invite this player"));
        }
        g.invites.insert(target, expires_at);
        Ok(())
    }
    /// Prunes expired invitations first, and refuses targets already in a group of the same kind.
    pub fn invite_at(
        &mut self,
        id: &DefId,
        actor: AccountId,
        target: AccountId,
        now: u64,
        expires_at: u64,
    ) -> ComfortResult<()> {
        if expires_at <= now {
            return Err(ComfortError::validation(
                "invitation expiry must be in the future",
            ));
        }
        if actor == target {
            return Err(ComfortError::validation("cannot invite yourself"));
        }
        let kind = self.get(id)?.kind;
        if self.of(target, kind).is_some() {
            return Err(ComfortError::conflict("player is already in a group"));
        }
        let g = self.edit(id)?;
        if g.rank(actor)? < Rank::Officer {
            return Err(ComfortError::forbidden("only officers can invite"));
        }
        g.prune_invites(now);
        if g.members.contains_key(&target)
            || (!g.invites.contains_key(&target) && g.invites.len() >= g.kind.capacity())
        {
            return Err(ComfortError::conflict("cannot invite this player"));
        }
        g.invites.insert(target, expires_at);
        Ok(())
    }
    pub fn decline(&mut self, id: &DefId, account: AccountId) -> ComfortResult<()> {
        let g = self.edit(id)?;
        if g.invites.remove(&account).is_none() {
            return Err(ComfortError::not_found("no invitation to decline"));
        }
        Ok(())
    }
    /// An invitation is used up by the attempt to accept it.
    pub fn accept(&mut self, id: &DefId, account: AccountId, now: u64) -> ComfortResult<()> {
        let kind = self.get(id)?.kind;
        if self.of(account, kind).is_some() {
            return Err(ComfortError::conflict("already in a group"));
        }
        let g = self.edit(id)?;
        if g.invites.remove(&account).is_none_or(|t| now >= t) {
            return Err(ComfortError::forbidden("no valid invitation"));
        }
        if g.members.len() >= g.kind.capacity() {
            return Err(ComfortError::limit_exceeded("group is full"));
        }
        g.members.insert(account, Rank::Member);
        Ok(())
    }
    /// Leaves, or removes someone of lower rank. The most senior remaining member
    /// succeeds a leader. The last member dissolves the group.
    pub fn remove(&mut self, id: &DefId, actor: AccountId, target: AccountId) -> ComfortResult<()> {
        let g = self.edit(id)?;
        let (own, other) = (g.rank(actor)?, g.rank(target)?);
        if actor != target && (own < Rank::Officer || other >= own) {
            return Err(ComfortError::forbidden("cannot remove this member"));
        }
        g.members.remove(&target);
        if other == Rank::Leader {
            let heir = g
                .members
                .iter()
                .max_by_key(|(a, r)| (**r, std::cmp::Reverse(**a)))
                .map(|(a, _)| *a);
            if let Some(heir) = heir {
                g.members.insert(heir, Rank::Leader);
            }
        }
        if g.members.is_empty() {
            self.groups.remove(id);
        }
        Ok(())
    }
    /// Only the leader changes ranks. Appointing a new leader steps down.
    pub fn set_rank(
        &mut self,
        id: &DefId,
        actor: AccountId,
        target: AccountId,
        rank: Rank,
    ) -> ComfortResult<()> {
        let g = self.edit(id)?;
        if g.rank(actor)? != Rank::Leader || actor == target {
            return Err(ComfortError::forbidden("only the leader can change ranks"));
        }
        g.rank(target)?;
        if rank == Rank::Leader {
            g.members.insert(actor, Rank::Officer);
        }
        g.members.insert(target, rank);
        Ok(())
    }
    /// Only the leader changes the minimum rank allowed to withdraw from the vault.
    pub fn set_vault_policy(
        &mut self,
        id: &DefId,
        actor: AccountId,
        min_rank: Rank,
    ) -> ComfortResult<()> {
        let g = self.edit(id)?;
        if g.rank(actor)? != Rank::Leader {
            return Err(ComfortError::forbidden(
                "only the leader can change vault permissions",
            ));
        }
        g.vault_withdraw_rank = min_rank;
        Ok(())
    }
    /// Records a confirmed ledger vault movement by guild serial and binds the
    /// container ID on first use. Returns `true` if the guild record changed.
    pub fn record_vault_by_serial(
        &mut self,
        serial: u64,
        container: ContainerId,
        entry: VaultEntry,
    ) -> bool {
        let Some(g) = self.groups.values_mut().find(|g| g.serial == serial) else {
            return false;
        };
        let mut changed = false;
        if g.vault.is_none() {
            g.vault = Some(container);
            changed = true;
        }
        if !g.vault_log.iter().any(|e| e.receipt == entry.receipt) {
            g.vault_log.push(entry);
            if g.vault_log.len() > MAX_VAULT_LOG {
                let drop = g.vault_log.len() - MAX_VAULT_LOG;
                g.vault_log.drain(..drop);
            }
            changed = true;
        }
        changed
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
    fn leaders(g: &Group) -> usize {
        g.members.values().filter(|r| **r == Rank::Leader).count()
    }

    #[test]
    fn expired_invites_are_refused_and_pruned() {
        let mut groups = Groups::default();
        let gid = id("coral");
        groups
            .create(gid.clone(), GroupKind::Guild, "Coral", who(1))
            .unwrap();
        groups.invite_at(&gid, who(1), who(2), 10, 100).unwrap();
        assert_eq!(groups.invites_for(who(2), GroupKind::Guild, 99).len(), 1);
        assert!(groups.invites_for(who(2), GroupKind::Guild, 100).is_empty());
        // Accepting at or after expiry fails and consumes the invite.
        assert!(groups.accept(&gid, who(2), 100).is_err());
        assert!(groups.get(&gid).unwrap().invites().is_empty());
        // Expired invites do not permanently occupy invite capacity.
        for n in 10..110 {
            groups.invite_at(&gid, who(1), who(n), 10, 50).unwrap();
        }
        assert!(groups.invite_at(&gid, who(1), who(200), 10, 50).is_err());
        groups.invite_at(&gid, who(1), who(200), 50, 200).unwrap();
        assert_eq!(groups.get(&gid).unwrap().invites().len(), 1);
    }

    #[test]
    fn leader_transfer_and_sequential_leaves_keep_exactly_one_leader() {
        let mut groups = Groups::default();
        let gid = id("reef");
        groups
            .create(gid.clone(), GroupKind::Guild, "Reef", who(1))
            .unwrap();
        for n in [2, 3, 4] {
            groups.invite_at(&gid, who(1), who(n), 0, 100).unwrap();
            groups.accept(&gid, who(n), 1).unwrap();
        }
        groups
            .set_rank(&gid, who(1), who(3), Rank::Officer)
            .unwrap();
        // Transfer leadership to 2; 1 steps down to Officer.
        groups.set_rank(&gid, who(1), who(2), Rank::Leader).unwrap();
        let g = groups.get(&gid).unwrap();
        assert_eq!(leaders(g), 1);
        assert_eq!(g.leader(), Some(who(2)));
        assert_eq!(g.rank_of(who(1)), Some(Rank::Officer));

        // Non-leader cannot transfer or change ranks.
        assert!(groups.set_rank(&gid, who(1), who(3), Rank::Leader).is_err());
        assert!(groups
            .set_rank(&gid, who(2), who(2), Rank::Officer)
            .is_err());

        // Leader leaves: most senior remaining (lowest AccountId among Officers -> who(1)) succeeds.
        groups.remove(&gid, who(2), who(2)).unwrap();
        let g = groups.get(&gid).unwrap();
        assert_eq!(leaders(g), 1);
        assert_eq!(g.leader(), Some(who(1)));

        // New leader leaves immediately: next Officer (who(3)) succeeds.
        groups.remove(&gid, who(1), who(1)).unwrap();
        let g = groups.get(&gid).unwrap();
        assert_eq!(leaders(g), 1);
        assert_eq!(g.leader(), Some(who(3)));

        // Transfer to someone who already left fails and keeps current leader.
        assert!(groups.set_rank(&gid, who(3), who(1), Rank::Leader).is_err());
        assert_eq!(groups.get(&gid).unwrap().leader(), Some(who(3)));

        // Remaining leader leaves -> Member who(4) succeeds; when who(4) leaves -> dissolved.
        groups.remove(&gid, who(3), who(3)).unwrap();
        let g = groups.get(&gid).unwrap();
        assert_eq!(leaders(g), 1);
        assert_eq!(g.leader(), Some(who(4)));
        groups.remove(&gid, who(4), who(4)).unwrap();
        assert!(groups.get(&gid).is_err());
    }

    #[test]
    fn duplicate_names_and_guild_cap_are_refused() {
        let mut groups = Groups::default();
        let slug = Groups::slug_for("Sea Stars!").unwrap();
        assert_eq!(slug.as_str(), "sea-stars");
        groups
            .create(slug, GroupKind::Guild, "Sea Stars!", who(1))
            .unwrap();
        // Same name with different casing or different slug is refused.
        assert!(groups
            .create(id("other-id"), GroupKind::Guild, "sea stars!", who(2))
            .is_err());
        for n in 2..=MAX_GUILDS {
            let gid = id(&format!("g{n}"));
            groups
                .create(gid, GroupKind::Guild, &format!("Guild {n}"), who(n as u64))
                .unwrap();
        }
        assert!(groups
            .create(id("overflow"), GroupKind::Guild, "Overflow", who(999))
            .is_err());
    }

    #[test]
    fn serials_never_repeat_and_legacy_v1_json_loads_cleanly() {
        let mut groups = Groups::default();
        let gid = id("tide");
        groups
            .create(gid.clone(), GroupKind::Guild, "Tide", who(1))
            .unwrap();
        let first = groups.get(&gid).unwrap().serial();
        assert_eq!(first, 1);
        groups.remove(&gid, who(1), who(1)).unwrap();
        groups
            .create(gid.clone(), GroupKind::Guild, "Tide", who(2))
            .unwrap();
        let second = groups.get(&gid).unwrap().serial();
        assert_eq!(second, 2);
        assert_ne!(first, second);

        // Legacy V1 flat map JSON without next_serial or serial fields loads with unique serials.
        let v1 = r#"{"alpha":{"name":"Alpha","kind":"guild","members":{"1":"leader"}},"beta":{"name":"Beta","kind":"guild","members":{"2":"leader"}}}"#;
        let mut parsed: Groups = serde_json::from_str(v1).unwrap();
        let s1 = parsed.get(&id("alpha")).unwrap().serial();
        let s2 = parsed.get(&id("beta")).unwrap().serial();
        assert!(s1 > 0 && s2 > 0 && s1 != s2);
        parsed
            .create(id("gamma"), GroupKind::Guild, "Gamma", who(3))
            .unwrap();
        let s3 = parsed.get(&id("gamma")).unwrap().serial();
        assert!(s3 > s1 && s3 > s2);
    }

    #[test]
    fn vault_rights_revocation_policy_and_bounded_log() {
        let mut groups = Groups::default();
        let gid = id("vault-test");
        groups
            .create(gid.clone(), GroupKind::Guild, "Vault Test", who(1))
            .unwrap();
        let serial = groups.get(&gid).unwrap().serial();
        groups.invite_at(&gid, who(1), who(2), 0, 100).unwrap();
        groups.accept(&gid, who(2), 1).unwrap();
        // Default policy: Officer+ can withdraw; Member can deposit but not withdraw.
        let g = groups.get(&gid).unwrap();
        assert_eq!(g.vault_withdraw_rank(), Rank::Officer);
        assert!(g.can_deposit(who(2)).is_ok());
        assert!(g.can_withdraw(who(2)).is_err());
        assert!(g.can_withdraw(who(1)).is_ok());
        assert!(g.can_deposit(who(3)).is_err());

        // Promote to Officer -> can withdraw; demote back -> immediately refused.
        groups
            .set_rank(&gid, who(1), who(2), Rank::Officer)
            .unwrap();
        assert!(groups.get(&gid).unwrap().can_withdraw(who(2)).is_ok());
        groups.set_rank(&gid, who(1), who(2), Rank::Member).unwrap();
        assert!(groups.get(&gid).unwrap().can_withdraw(who(2)).is_err());

        // Only leader can change vault policy.
        assert!(groups.set_vault_policy(&gid, who(2), Rank::Member).is_err());
        groups.set_vault_policy(&gid, who(1), Rank::Member).unwrap();
        assert!(groups.get(&gid).unwrap().can_withdraw(who(2)).is_ok());
        groups.set_vault_policy(&gid, who(1), Rank::Leader).unwrap();
        assert!(groups.get(&gid).unwrap().can_withdraw(who(2)).is_err());

        // Log is deduplicated by receipt and bounded by MAX_VAULT_LOG.
        let cid = ContainerId::new(77).unwrap();
        for r in 1..=(MAX_VAULT_LOG as u64 + 5) {
            assert!(groups.record_vault_by_serial(
                serial,
                cid,
                VaultEntry {
                    receipt: r,
                    actor: who(1),
                    deposit: true,
                    item: 2,
                    count: 1,
                    at: r * 10,
                },
            ));
        }
        // Duplicate receipt is ignored.
        assert!(!groups.record_vault_by_serial(
            serial,
            cid,
            VaultEntry {
                receipt: MAX_VAULT_LOG as u64 + 5,
                actor: who(1),
                deposit: true,
                item: 2,
                count: 1,
                at: 999,
            },
        ));
        let g = groups.get(&gid).unwrap();
        assert_eq!(g.vault(), Some(cid));
        assert_eq!(g.vault_log().len(), MAX_VAULT_LOG);
        assert_eq!(g.vault_log().first().unwrap().receipt, 6);
        assert_eq!(
            g.vault_log().last().unwrap().receipt,
            MAX_VAULT_LOG as u64 + 5
        );

        // Older serialized Group records without vault fields still deserialize cleanly.
        let old_json = r#"{"name":"Legacy","kind":"guild","members":{"1":"leader"}}"#;
        let legacy: Group = serde_json::from_str(old_json).unwrap();
        assert_eq!(legacy.vault(), None);
        assert_eq!(legacy.vault_withdraw_rank(), Rank::Officer);
        assert!(legacy.vault_log().is_empty());
    }
}
