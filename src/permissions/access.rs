//! Per-resource ownership for worlds, regions and containers.
//!
//! A level is a role with default rights. Single rights can be added to or taken
//! from a member. Nobody can hand out a right or a role they do not hold.
use crate::base::{AccountId, ComfortError, ComfortResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Ordered from weakest to strongest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    None,
    #[default]
    Visit,
    Interact,
    /// Builder.
    Build,
    /// Administrator.
    Manage,
    CoOwner,
    Owner,
}

impl Access {
    /// Rights that come with the level.
    pub fn grants(self, action: WorldAction) -> bool {
        use WorldAction::*;
        let needed = match action {
            InteractProtected => Self::Interact,
            Place | Break | ModifyObjects => Self::Build,
            ManageAccess | ManageLocks => Self::Manage,
            ManageSettings => Self::CoOwner,
            TransferOwnership => Self::Owner,
        };
        self >= needed
    }
    /// Role name shown to players.
    pub fn role(self) -> &'static str {
        match self {
            Self::None => "banned",
            Self::Visit => "visitor",
            Self::Interact => "guest",
            Self::Build => "builder",
            Self::Manage => "administrator",
            Self::CoOwner => "co-owner",
            Self::Owner => "owner",
        }
    }
}

/// Something a player may be allowed to do in a world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldAction {
    Place,
    Break,
    ModifyObjects,
    InteractProtected,
    ManageAccess,
    ManageSettings,
    ManageLocks,
    TransferOwnership,
}

impl WorldAction {
    pub const ALL: [Self; 8] = [
        Self::Place,
        Self::Break,
        Self::ModifyObjects,
        Self::InteractProtected,
        Self::ManageAccess,
        Self::ManageSettings,
        Self::ManageLocks,
        Self::TransferOwnership,
    ];
    /// Bound to a position, so regions decide about it.
    pub fn is_local(self) -> bool {
        self <= Self::InteractProtected
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Place => "place",
            Self::Break => "break",
            Self::ModifyObjects => "modify",
            Self::InteractProtected => "interact",
            Self::ManageAccess => "access",
            Self::ManageSettings => "settings",
            Self::ManageLocks => "locks",
            Self::TransferOwnership => "transfer",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == name)
    }
}

/// Rights of one member that differ from their level.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Overrides {
    allow: BTreeSet<WorldAction>,
    deny: BTreeSet<WorldAction>,
}

/// One change of an access list, as requested and as recorded in the audit log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AccessChange {
    SetLevel {
        target: AccountId,
        level: Access,
    },
    Remove {
        target: AccountId,
    },
    /// `None` returns to what the level grants.
    SetRight {
        target: AccountId,
        action: WorldAction,
        allowed: Option<bool>,
    },
    /// Level of everyone who is not listed.
    SetPublic {
        level: Access,
    },
    Transfer {
        to: AccountId,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessList {
    owner: Option<AccountId>,
    /// Level for everyone who is not listed.
    pub public: Access,
    members: BTreeMap<AccountId, Access>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    overrides: BTreeMap<AccountId, Overrides>,
}

impl AccessList {
    pub const MAX_MEMBERS: usize = 256;
    /// The most a world can give to players who are not listed.
    const MAX_PUBLIC: Access = Access::Build;

    pub fn owned_by(owner: AccountId) -> Self {
        Self {
            owner: Some(owner),
            ..Self::default()
        }
    }
    pub fn owner(&self) -> Option<AccountId> {
        self.owner
    }
    /// A listed member keeps exactly the listed level, so `None` bans.
    pub fn level(&self, account: AccountId) -> Access {
        if self.owner == Some(account) {
            Access::Owner
        } else {
            self.members.get(&account).copied().unwrap_or(self.public)
        }
    }
    pub fn require(&self, account: AccountId, needed: Access) -> ComfortResult<()> {
        if self.level(account) >= needed {
            Ok(())
        } else {
            Err(ComfortError::forbidden("insufficient access"))
        }
    }
    /// Listed members, without the owner.
    pub fn members(&self) -> impl Iterator<Item = (AccountId, Access)> + '_ {
        self.members.iter().map(|(a, l)| (*a, *l))
    }
    /// Rights of a member that differ from their level.
    pub fn exceptions(&self, account: AccountId) -> impl Iterator<Item = (WorldAction, bool)> + '_ {
        self.overrides.get(&account).into_iter().flat_map(|o| {
            let deny = o.deny.iter().map(|a| (*a, false));
            o.allow.iter().map(|a| (*a, true)).chain(deny)
        })
    }
    pub fn allows(&self, account: AccountId, action: WorldAction) -> bool {
        let level = self.level(account);
        if matches!(level, Access::None | Access::Owner) {
            return level == Access::Owner;
        }
        match self.overrides.get(&account) {
            Some(o) if o.deny.contains(&action) => false,
            Some(o) if o.allow.contains(&action) => true,
            _ => level.grants(action),
        }
    }
    pub fn permit(&self, account: AccountId, action: WorldAction) -> ComfortResult<()> {
        if self.allows(account, action) {
            Ok(())
        } else {
            Err(ComfortError::forbidden("insufficient access"))
        }
    }
    /// Whether the actor holds every right that comes with a level. Without this
    /// check someone denied a right could give it to a friend as part of a role.
    fn holds_all(&self, actor: AccountId, level: Access) -> bool {
        WorldAction::ALL
            .into_iter()
            .all(|a| !level.grants(a) || self.allows(actor, a))
    }
    /// The one entry point for changes requested by players.
    pub fn apply(&mut self, actor: AccountId, change: &AccessChange) -> ComfortResult<()> {
        match *change {
            AccessChange::SetLevel { target, level } => self.set(actor, target, level),
            AccessChange::Remove { target } => self.remove(actor, target),
            AccessChange::SetRight {
                target,
                action,
                allowed,
            } => self.set_right(actor, target, action, allowed),
            AccessChange::SetPublic { level } => self.set_public(actor, level),
            AccessChange::Transfer { to } => self.transfer(actor, to),
        }
    }
    /// Members with the right may set levels below their own on members below
    /// their own. A new level ends all exceptions of the member.
    pub fn set(&mut self, actor: AccountId, target: AccountId, level: Access) -> ComfortResult<()> {
        self.permit(actor, WorldAction::ManageAccess)?;
        let own = self.level(actor);
        if level >= own || self.level(target) >= own {
            return Err(ComfortError::forbidden(
                "cannot change an equal or higher level",
            ));
        }
        if !self.holds_all(actor, level) {
            return Err(ComfortError::forbidden(
                "this role has rights you do not have",
            ));
        }
        if !self.members.contains_key(&target) && self.members.len() >= Self::MAX_MEMBERS {
            return Err(ComfortError::limit_exceeded("access list full"));
        }
        self.members.insert(target, level);
        self.overrides.remove(&target);
        Ok(())
    }
    /// Adds or takes a single right. Only listed members can have exceptions.
    pub fn set_right(
        &mut self,
        actor: AccountId,
        target: AccountId,
        action: WorldAction,
        allowed: Option<bool>,
    ) -> ComfortResult<()> {
        self.permit(actor, WorldAction::ManageAccess)?;
        if action == WorldAction::TransferOwnership {
            return Err(ComfortError::forbidden("only owners transfer worlds"));
        }
        if self.level(target) >= self.level(actor) {
            return Err(ComfortError::forbidden(
                "cannot change an equal or higher level",
            ));
        }
        // Also covers lifting a denial, which gives the right back.
        if allowed != Some(false) {
            self.permit(actor, action)?;
        }
        if !matches!(self.members.get(&target), Some(l) if *l != Access::None) {
            return Err(ComfortError::not_found("give this player a role first"));
        }
        let o = self.overrides.entry(target).or_default();
        o.allow.remove(&action);
        o.deny.remove(&action);
        match allowed {
            Some(true) => o.allow.insert(action),
            Some(false) => o.deny.insert(action),
            None => true,
        };
        if *o == Overrides::default() {
            self.overrides.remove(&target);
        }
        Ok(())
    }
    /// Opens a world for building by everyone, or locks it again.
    pub fn set_public(&mut self, actor: AccountId, level: Access) -> ComfortResult<()> {
        self.permit(actor, WorldAction::ManageLocks)?;
        if !matches!(level, Access::Visit | Self::MAX_PUBLIC) || !self.holds_all(actor, level) {
            return Err(ComfortError::forbidden("cannot open the world this far"));
        }
        self.public = level;
        Ok(())
    }
    pub fn remove(&mut self, actor: AccountId, target: AccountId) -> ComfortResult<()> {
        let own = self.level(actor);
        if actor != target
            && (!self.allows(actor, WorldAction::ManageAccess) || self.level(target) >= own)
        {
            return Err(ComfortError::forbidden("cannot remove this member"));
        }
        // Leaving must not lift a ban.
        let restricted = self.members.get(&target) == Some(&Access::None)
            || self.exceptions(target).any(|(_, allowed)| !allowed);
        if restricted && actor == target {
            return Err(ComfortError::forbidden("cannot remove this member"));
        }
        // Who is not listed has the public level, which may be more than the listed
        // one. It is compared with an open world, as this one may be opened later.
        let gains = |a: &WorldAction| Self::MAX_PUBLIC.grants(*a) && !self.allows(target, *a);
        if (WorldAction::ALL.iter().filter(|a| gains(a))).any(|a| !self.allows(actor, *a)) {
            return Err(ComfortError::forbidden(
                "this would give rights you do not have",
            ));
        }
        self.members.remove(&target);
        self.overrides.remove(&target);
        Ok(())
    }
    /// The previous owner loses all access unless added again.
    pub fn transfer(&mut self, actor: AccountId, to: AccountId) -> ComfortResult<()> {
        self.require(actor, Access::Owner)?;
        if self.members.get(&to) == Some(&Access::None) {
            return Err(ComfortError::conflict("recipient is banned"));
        }
        if self.owner == Some(to) {
            return Err(ComfortError::validation("already the owner"));
        }
        self.members.remove(&to);
        self.overrides.remove(&to);
        self.owner = Some(to);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn levels_are_enforced() {
        let [a, b, c] = [1, 2, 3].map(|n| AccountId::new(n).unwrap());
        let mut l = AccessList::owned_by(a);
        assert!(l.set(b, b, Access::Build).is_err());
        l.set(a, b, Access::Manage).unwrap();
        assert!(l.set(b, c, Access::Manage).is_err());
        l.set(b, c, Access::None).unwrap();
        assert!(l.require(c, Access::Visit).is_err() && l.remove(c, c).is_err());
        assert!(l.set(b, a, Access::None).is_err());
        assert!(l.transfer(b, b).is_err() && l.transfer(a, c).is_err());
        l.transfer(a, b).unwrap();
        assert_eq!((l.level(a), l.level(b)), (Access::Visit, Access::Owner));
    }

    #[test]
    fn roles_have_the_documented_rights() {
        let rights = |l: Access| WorldAction::ALL.iter().filter(|a| l.grants(**a)).count();
        let all = [
            Access::None,
            Access::Visit,
            Access::Interact,
            Access::Build,
            Access::Manage,
            Access::CoOwner,
            Access::Owner,
        ];
        assert_eq!(all.map(rights), [0, 0, 1, 4, 6, 7, 8]);
        for a in WorldAction::ALL {
            assert_eq!(WorldAction::parse(a.name()), Some(a));
        }
    }

    #[test]
    fn rights_cannot_be_gained_through_others() {
        let [owner, admin, friend, builder] = [1, 2, 3, 4].map(|n| AccountId::new(n).unwrap());
        let mut l = AccessList::owned_by(owner);
        l.set(owner, admin, Access::Manage).unwrap();
        l.set_right(owner, admin, WorldAction::Break, Some(false))
            .unwrap();
        // Neither alone nor through a role, a right or an open world.
        assert!(l.set_right(admin, admin, WorldAction::Break, None).is_err());
        assert!(l.set(admin, friend, Access::Build).is_err());
        assert!(l.set_public(admin, Access::Build).is_err());
        assert!(l.remove(admin, admin).is_err(), "leaving lifts the denial");
        l.set(owner, friend, Access::Build).unwrap();
        l.set_right(owner, friend, WorldAction::Break, Some(false))
            .unwrap();
        assert!(l
            .set_right(admin, friend, WorldAction::Break, None)
            .is_err());
        assert!(!l.allows(friend, WorldAction::Break) && l.allows(friend, WorldAction::Place));
        // Someone below administrator who may manage access stays below.
        l.set(owner, builder, Access::Build).unwrap();
        l.set_right(owner, builder, WorldAction::ManageAccess, Some(true))
            .unwrap();
        for level in [Access::Build, Access::Manage, Access::Owner] {
            assert!(l.set(builder, friend, level).is_err(), "{level:?}");
        }
        assert!(l.set(builder, admin, Access::None).is_err());
        for to in [admin, friend, builder] {
            for by in [admin, friend, builder] {
                let r = l.set_right(by, to, WorldAction::TransferOwnership, Some(true));
                assert!(r.is_err() && l.transfer(by, to).is_err());
            }
        }
        // A demotion takes effect at once and drops added rights.
        l.set(owner, builder, Access::Visit).unwrap();
        assert!(!WorldAction::ALL.iter().any(|a| l.allows(builder, *a)));
        assert!(l.set(builder, friend, Access::Visit).is_err());
    }

    #[test]
    fn removal_cannot_give_more_than_the_actor_holds() {
        let [owner, admin, friend] = [1, 2, 3].map(|n| AccountId::new(n).unwrap());
        let mut l = AccessList::owned_by(owner);
        l.set(owner, admin, Access::Manage).unwrap();
        l.set(owner, friend, Access::Visit).unwrap();
        // Leaving now would pay off as soon as the world is opened.
        assert!(l.remove(friend, friend).is_err());
        l.set_public(owner, Access::Build).unwrap();
        // The world is open, but this visitor was told not to build.
        assert!(l.remove(friend, friend).is_err());
        l.set_right(owner, admin, WorldAction::Break, Some(false))
            .unwrap();
        assert!(l.remove(admin, friend).is_err());
        assert!(!l.allows(friend, WorldAction::Break));
        // Someone who holds the rights may still do it, and leaving is free
        // where it gives nothing.
        l.set_right(owner, admin, WorldAction::Break, None).unwrap();
        l.remove(admin, friend).unwrap();
        assert!(l.allows(friend, WorldAction::Break));
        l.remove(admin, admin).unwrap();
        assert!(!l.allows(admin, WorldAction::ManageAccess));
    }
}
