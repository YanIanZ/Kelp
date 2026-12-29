use super::{Decision, Grant, Permissions, Role, Scope};
use crate::base::{AccountId, ComfortError, ComfortResult, DefId, PermissionId, WorldId};
use std::collections::BTreeMap;

/// Fluent role definition. The first mistake is reported by [`Self::define`].
///
/// ```
/// use kelp_server::permissions::{Permissions, RoleBuilder};
/// let mut permissions = Permissions::default();
/// RoleBuilder::new("helper").allow("chat.*").deny("chat.global").define(&mut permissions)?;
/// RoleBuilder::new("moderator").inherits("helper").allow("moderation.mute").define(&mut permissions)?;
/// # Ok::<(), kelp_server::base::ComfortError>(())
/// ```
#[derive(Clone, Debug)]
pub struct RoleBuilder(ComfortResult<(DefId, Role)>);

impl RoleBuilder {
    pub fn new(id: &str) -> Self {
        Self(DefId::parse(id).map(|id| (id, Role::default())))
    }
    fn with(self, edit: impl FnOnce(&mut Role) -> ComfortResult<()>) -> Self {
        Self(self.0.and_then(|(id, mut role)| {
            edit(&mut role)?;
            Ok((id, role))
        }))
    }
    pub fn inherits(self, role: &str) -> Self {
        self.with(|r| {
            r.inherits.insert(DefId::parse(role)?);
            Ok(())
        })
    }
    pub fn grant(self, grant: Grant) -> Self {
        self.with(|r| {
            r.grants.push(grant);
            Ok(())
        })
    }
    pub fn allow(self, pattern: &str) -> Self {
        match Grant::allow(pattern) {
            Ok(g) => self.grant(g),
            Err(e) => self.with(|_| Err(e)),
        }
    }
    /// Wins over every allow, including those of other roles.
    pub fn deny(self, pattern: &str) -> Self {
        match Grant::deny(pattern) {
            Ok(g) => self.grant(g),
            Err(e) => self.with(|_| Err(e)),
        }
    }
    pub fn allow_in(self, world: &WorldId, pattern: &str) -> Self {
        match Grant::allow(pattern) {
            Ok(g) => self.grant(g.in_world(world.clone())),
            Err(e) => self.with(|_| Err(e)),
        }
    }
    pub fn build(self) -> ComfortResult<(DefId, Role)> {
        self.0
    }
    pub fn define(self, permissions: &mut Permissions) -> ComfortResult<DefId> {
        let (id, role) = self.0?;
        permissions.define_role(id.clone(), role)?;
        Ok(id)
    }
}

/// All permissions the game checks, with a description of each. Finds patterns
/// in roles that match nothing, which are usually spelling mistakes.
#[derive(Clone, Debug, Default)]
pub struct PermissionCatalog(BTreeMap<PermissionId, String>);

impl PermissionCatalog {
    pub fn register(&mut self, id: &str, about: &str) -> ComfortResult<PermissionId> {
        let id = PermissionId::parse(id)?;
        if about.trim().is_empty() || self.0.contains_key(&id) {
            return Err(ComfortError::conflict(format!(
                "{id} is a duplicate or has no description"
            )));
        }
        self.0.insert(id.clone(), about.into());
        Ok(id)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&PermissionId, &str)> {
        self.0.iter().map(|(id, about)| (id, about.as_str()))
    }
    /// Patterns of a role that match no registered permission.
    pub fn unknown<'a>(&self, role: &'a Role) -> Vec<&'a str> {
        role.grants
            .iter()
            .filter(|g| !self.0.keys().any(|p| g.pattern.matches(p)))
            .map(|g| g.pattern.0.as_str())
            .collect()
    }
    /// What an account may do and why, for every registered permission.
    pub fn explain<'a>(
        &'a self,
        permissions: &'a Permissions,
        account: AccountId,
        scope: &'a Scope,
        now: u64,
    ) -> impl Iterator<Item = (&'a PermissionId, Decision)> + 'a {
        self.0
            .keys()
            .map(move |p| (p, permissions.inspect(account, p, scope, now)))
    }
}
