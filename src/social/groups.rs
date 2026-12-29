use crate::base::{AccountId, ComfortError, ComfortResult, DefId};
use crate::text::TextRules;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKind {
    /// Temporary, up to 8 players.
    Party,
    /// Permanent, up to 100 players.
    Guild,
}

impl GroupKind {
    fn capacity(self) -> usize {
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

/// Always has exactly one leader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub kind: GroupKind,
    members: BTreeMap<AccountId, Rank>,
    /// Invited account and expiry.
    invites: BTreeMap<AccountId, u64>,
}

impl Group {
    pub fn members(&self) -> &BTreeMap<AccountId, Rank> {
        &self.members
    }
    fn rank(&self, account: AccountId) -> ComfortResult<Rank> {
        self.members
            .get(&account)
            .copied()
            .ok_or_else(|| ComfortError::forbidden("not a member"))
    }
}

/// An account belongs to at most one group of each kind.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Groups(BTreeMap<DefId, Group>);

impl Groups {
    pub fn get(&self, id: &DefId) -> ComfortResult<&Group> {
        self.0
            .get(id)
            .ok_or_else(|| ComfortError::not_found(format!("group {id}")))
    }
    fn edit(&mut self, id: &DefId) -> ComfortResult<&mut Group> {
        self.0
            .get_mut(id)
            .ok_or_else(|| ComfortError::not_found(format!("group {id}")))
    }
    pub fn of(&self, account: AccountId, kind: GroupKind) -> Option<(&DefId, &Group)> {
        self.0
            .iter()
            .find(|(_, g)| g.kind == kind && g.members.contains_key(&account))
    }
    pub fn create(
        &mut self,
        id: DefId,
        kind: GroupKind,
        name: &str,
        leader: AccountId,
    ) -> ComfortResult<()> {
        TextRules::line(2, 32).check(name)?;
        if self.0.contains_key(&id) || self.of(leader, kind).is_some() {
            return Err(ComfortError::conflict(
                "group exists or you are already in one",
            ));
        }
        let members = BTreeMap::from([(leader, Rank::Leader)]);
        self.0.insert(
            id,
            Group {
                name: name.into(),
                kind,
                members,
                invites: BTreeMap::new(),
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
            self.0.remove(id);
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
}
