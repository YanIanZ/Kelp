//! Role-based permissions and ownership. Checks take the current time and must
//! run when a mutation is applied, not when its menu was opened.
pub mod access;
mod builder;
use crate::base::{AccountId, ComfortError, ComfortResult, DefId, PermissionId, Ring, WorldId};
pub use access::{Access, AccessChange, AccessList, WorldAction};
pub use builder::{PermissionCatalog, RoleBuilder};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// `world.edit`, `world.*` or `*`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Pattern(String);

impl Pattern {
    pub fn parse(raw: &str) -> ComfortResult<Self> {
        if raw != "*" {
            PermissionId::parse(raw.strip_suffix(".*").unwrap_or(raw))?;
        }
        Ok(Self(raw.to_owned()))
    }
    pub fn matches(&self, permission: &PermissionId) -> bool {
        match self.0.strip_suffix('*') {
            Some(prefix) => permission.as_str().starts_with(prefix),
            None => self.0 == permission.as_str(),
        }
    }
}
impl TryFrom<String> for Pattern {
    type Error = ComfortError;
    fn try_from(s: String) -> ComfortResult<Self> {
        Self::parse(&s)
    }
}
impl From<Pattern> for String {
    fn from(p: Pattern) -> String {
        p.0
    }
}

/// Where a grant applies.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Global,
    World(WorldId),
}

impl Scope {
    fn covers(&self, target: &Self) -> bool {
        matches!(self, Self::Global) || self == target
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub pattern: Pattern,
    /// A deny always wins over any allow, at any scope that applies.
    #[serde(default)]
    pub deny: bool,
    #[serde(default)]
    pub scope: Scope,
    #[serde(default)]
    pub expires_at: Option<u64>,
}

impl Grant {
    pub fn allow(pattern: &str) -> ComfortResult<Self> {
        Ok(Self {
            pattern: Pattern::parse(pattern)?,
            deny: false,
            scope: Scope::Global,
            expires_at: None,
        })
    }
    pub fn deny(pattern: &str) -> ComfortResult<Self> {
        Ok(Self {
            deny: true,
            ..Self::allow(pattern)?
        })
    }
    pub fn in_world(mut self, world: WorldId) -> Self {
        self.scope = Scope::World(world);
        self
    }
    pub fn until(mut self, ms: u64) -> Self {
        self.expires_at = Some(ms);
        self
    }
    fn applies(&self, permission: &PermissionId, scope: &Scope, now: u64) -> bool {
        self.expires_at.is_none_or(|t| now < t)
            && self.scope.covers(scope)
            && self.pattern.matches(permission)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    #[serde(default)]
    pub inherits: BTreeSet<DefId>,
    #[serde(default)]
    pub grants: Vec<Grant>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Subject {
    #[serde(default)]
    roles: BTreeMap<DefId, Option<u64>>,
    #[serde(default)]
    grants: Vec<Grant>,
}

/// Why a check succeeded or failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed { by: String },
    Denied { by: Option<String> },
}

impl Decision {
    pub fn allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub at: u64,
    pub actor: Option<AccountId>,
    pub change: String,
}

/// Serializable roles and assignments.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionData {
    roles: BTreeMap<DefId, Role>,
    subjects: BTreeMap<AccountId, Subject>,
}

#[derive(Debug)]
pub struct Permissions {
    data: PermissionData,
    audit: Ring<AuditEntry>,
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            data: PermissionData::default(),
            audit: Ring::new(1024),
        }
    }
}

impl Permissions {
    pub fn restore(data: PermissionData) -> ComfortResult<Self> {
        for role in data.roles.keys() {
            data.lineage(role)?;
        }
        if let Some(id) = data
            .subjects
            .values()
            .flat_map(|s| s.roles.keys())
            .find(|id| !data.roles.contains_key(*id))
        {
            return Err(ComfortError::not_found(format!("role {id}")));
        }
        Ok(Self {
            data,
            ..Self::default()
        })
    }
    pub fn data(&self) -> &PermissionData {
        &self.data
    }
    pub fn audit(&self) -> &Ring<AuditEntry> {
        &self.audit
    }

    /// Parents must exist, which also makes inheritance cycles impossible.
    pub fn define_role(&mut self, id: DefId, role: Role) -> ComfortResult<()> {
        if self.data.roles.contains_key(&id) {
            return Err(ComfortError::conflict(format!("role {id} exists")));
        }
        if let Some(parent) = role
            .inherits
            .iter()
            .find(|p| !self.data.roles.contains_key(*p))
        {
            return Err(ComfortError::not_found(format!("parent role {parent}")));
        }
        self.data.roles.insert(id, role);
        Ok(())
    }

    /// `actor` is `None` for the server itself. Other actors need
    /// `permission.manage`, cannot allow or deny rights they lack, and need
    /// `permission.admin` to change anyone who can manage permissions.
    pub fn assign_role(
        &mut self,
        actor: Option<AccountId>,
        account: AccountId,
        role: &DefId,
        expires_at: Option<u64>,
        now: u64,
    ) -> ComfortResult<()> {
        let grants: Vec<Grant> = self
            .data
            .lineage(role)?
            .into_iter()
            .flat_map(|r| self.data.roles[&r].grants.clone())
            .collect();
        self.authorize_change(actor, account, &grants, now)?;
        let subject = self.data.subjects.entry(account).or_default();
        subject.roles.insert(role.clone(), expires_at);
        self.record(now, actor, format!("assign {role} to {account}"));
        Ok(())
    }

    pub fn revoke_role(
        &mut self,
        actor: Option<AccountId>,
        account: AccountId,
        role: &DefId,
        now: u64,
    ) -> ComfortResult<()> {
        self.authorize_change(actor, account, &[], now)?;
        let removed = self
            .data
            .subjects
            .get_mut(&account)
            .and_then(|s| s.roles.remove(role));
        if removed.is_none() {
            return Err(ComfortError::not_found("role is not assigned"));
        }
        self.record(now, actor, format!("revoke {role} from {account}"));
        Ok(())
    }

    pub fn grant(
        &mut self,
        actor: Option<AccountId>,
        account: AccountId,
        grant: Grant,
        now: u64,
    ) -> ComfortResult<()> {
        self.authorize_change(actor, account, std::slice::from_ref(&grant), now)?;
        let what = format!(
            "{} {} for {account}",
            if grant.deny { "deny" } else { "allow" },
            grant.pattern.0
        );
        let subject = self.data.subjects.entry(account).or_default();
        subject
            .grants
            .retain(|g| g.expires_at.is_none_or(|t| now < t));
        subject.grants.push(grant);
        self.record(now, actor, what);
        Ok(())
    }

    fn authorize_change(
        &self,
        actor: Option<AccountId>,
        target: AccountId,
        grants: &[Grant],
        now: u64,
    ) -> ComfortResult<()> {
        let Some(actor) = actor else { return Ok(()) };
        self.require(
            actor,
            &PermissionId::parse("permission.manage")?,
            &Scope::Global,
            now,
        )?;
        // Otherwise a junior manager could lock out or demote everyone above.
        let manage = PermissionId::parse("permission.manage")?;
        if self.inspect(target, &manage, &Scope::Global, now).allowed() {
            self.require(
                actor,
                &PermissionId::parse("permission.admin")?,
                &Scope::Global,
                now,
            )?;
        }
        let held = self.data.grants_of(actor, now);
        for wanted in grants {
            let covered = held.iter().any(|(_, g)| {
                !g.deny
                    && g.expires_at.is_none_or(|t| now < t)
                    && g.scope.covers(&wanted.scope)
                    && (g.pattern == wanted.pattern
                        || g.pattern
                            .0
                            .strip_suffix('*')
                            .is_some_and(|p| wanted.pattern.0.starts_with(p)))
            });
            // A held deny that overlaps the request in either direction blocks it.
            let blocked = held.iter().any(|(_, g)| {
                let (a, b) = (
                    g.pattern.0.trim_end_matches('*'),
                    wanted.pattern.0.trim_end_matches('*'),
                );
                g.deny
                    && g.expires_at.is_none_or(|t| now < t)
                    && (a.starts_with(b) || b.starts_with(a))
            });
            if !covered || blocked {
                return Err(ComfortError::forbidden(
                    "cannot grant a right you do not hold",
                ));
            }
        }
        Ok(())
    }

    fn record(&mut self, at: u64, actor: Option<AccountId>, change: String) {
        self.audit.push(AuditEntry { at, actor, change });
    }

    /// Explains the outcome. Unknown accounts have no permissions.
    pub fn inspect(
        &self,
        account: AccountId,
        permission: &PermissionId,
        scope: &Scope,
        now: u64,
    ) -> Decision {
        let mut allowed = None;
        for (source, grant) in self.data.grants_of(account, now) {
            if grant.applies(permission, scope, now) {
                if grant.deny {
                    return Decision::Denied { by: Some(source) };
                }
                allowed.get_or_insert(source);
            }
        }
        match allowed {
            Some(by) => Decision::Allowed { by },
            None => Decision::Denied { by: None },
        }
    }

    pub fn require(
        &self,
        account: AccountId,
        permission: &PermissionId,
        scope: &Scope,
        now: u64,
    ) -> ComfortResult<()> {
        if self.inspect(account, permission, scope, now).allowed() {
            Ok(())
        } else {
            Err(ComfortError::forbidden(format!("requires {permission}")))
        }
    }
}

impl PermissionData {
    /// The role followed by all ancestors.
    fn lineage(&self, role: &DefId) -> ComfortResult<BTreeSet<DefId>> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![role.clone()];
        while let Some(id) = stack.pop() {
            let role = self
                .roles
                .get(&id)
                .ok_or_else(|| ComfortError::not_found(format!("role {id}")))?;
            if seen.insert(id) {
                stack.extend(role.inherits.iter().cloned());
            }
        }
        Ok(seen)
    }

    fn grants_of(&self, account: AccountId, now: u64) -> Vec<(String, &Grant)> {
        let Some(subject) = self.subjects.get(&account) else {
            return Vec::new();
        };
        let mut out: Vec<_> = subject
            .grants
            .iter()
            .map(|g| ("direct".into(), g))
            .collect();
        let roles: BTreeSet<DefId> = subject
            .roles
            .iter()
            .filter(|(_, expiry)| expiry.is_none_or(|t| now < t))
            .flat_map(|(role, _)| self.lineage(role).unwrap_or_default())
            .collect();
        for id in roles {
            if let Some(role) = self.roles.get(&id) {
                out.extend(role.grants.iter().map(|g| (format!("role {id}"), g)));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> DefId {
        DefId::parse(s).unwrap()
    }
    fn perm(s: &str) -> PermissionId {
        PermissionId::parse(s).unwrap()
    }
    fn acct(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }

    fn setup() -> Permissions {
        let mut p = Permissions::default();
        let grants = vec![Grant::allow("world.visit").unwrap()];
        p.define_role(
            id("member"),
            Role {
                grants,
                ..Role::default()
            },
        )
        .unwrap();
        p.define_role(
            id("builder"),
            Role {
                inherits: [id("member")].into(),
                grants: vec![
                    Grant::allow("world.*").unwrap(),
                    Grant::deny("world.delete").unwrap(),
                ],
            },
        )
        .unwrap();
        p
    }

    #[test]
    fn inheritance_deny_scope_and_expiry() {
        let mut p = setup();
        let (a, g) = (acct(1), Scope::Global);
        let reef = WorldId::parse("REEF").unwrap();
        assert!(p.require(a, &perm("world.visit"), &g, 0).is_err());
        p.assign_role(None, a, &id("builder"), Some(100), 0)
            .unwrap();
        assert!(p.require(a, &perm("world.visit"), &g, 99).is_ok());
        assert!(p.require(a, &perm("world.visit"), &g, 100).is_err());
        assert_eq!(
            p.inspect(a, &perm("world.delete"), &g, 0),
            Decision::Denied {
                by: Some("role builder".into())
            }
        );
        let scoped = Grant::allow("chat.speak").unwrap().in_world(reef.clone());
        p.grant(None, a, scoped, 0).unwrap();
        assert!(p
            .require(a, &perm("chat.speak"), &Scope::World(reef), 0)
            .is_ok());
        assert!(p.require(a, &perm("chat.speak"), &g, 0).is_err());
        // "world.*" must not match "worldly.x".
        assert!(p.require(a, &perm("worldly.x"), &g, 0).is_err());
        assert_eq!(p.audit().len(), 2);
    }

    #[test]
    fn actors_cannot_escalate() {
        let mut p = setup();
        let (staff, target) = (acct(1), acct(2));
        assert!(p
            .assign_role(Some(staff), staff, &id("member"), None, 0)
            .is_err());
        p.grant(None, staff, Grant::allow("permission.manage").unwrap(), 0)
            .unwrap();
        p.assign_role(None, staff, &id("member"), None, 0).unwrap();
        p.assign_role(Some(staff), target, &id("member"), None, 0)
            .unwrap();
        assert!(p
            .assign_role(Some(staff), target, &id("builder"), None, 0)
            .is_err());
        assert!(p
            .grant(Some(staff), staff, Grant::allow("*").unwrap(), 0)
            .is_err());
        assert!(p
            .grant(Some(staff), target, Grant::deny("chat.speak").unwrap(), 0)
            .is_err());
        // Another manager is out of reach, for denies and demotions alike.
        let admin = acct(3);
        p.assign_role(None, admin, &id("member"), None, 0).unwrap();
        p.grant(None, admin, Grant::allow("*").unwrap(), 0).unwrap();
        let deny = Grant::deny("world.visit").unwrap();
        assert!(p.grant(Some(staff), admin, deny.clone(), 0).is_err());
        assert!(p.revoke_role(Some(staff), admin, &id("member"), 0).is_err());
        p.grant(Some(admin), staff, deny, 0).unwrap();
        p.revoke_role(Some(staff), target, &id("member"), 0)
            .unwrap();
        assert!(p
            .revoke_role(Some(staff), target, &id("member"), 0)
            .is_err());
    }

    #[test]
    fn restore_rejects_cycles_safely_and_dangling_roles() {
        let p = setup();
        let json = serde_json::to_string(p.data()).unwrap();
        assert_eq!(
            Permissions::restore(serde_json::from_str(&json).unwrap())
                .unwrap()
                .data(),
            p.data()
        );
        let dangling = r#"{"roles":{"a":{"inherits":["b"]}},"subjects":{}}"#;
        assert!(Permissions::restore(serde_json::from_str(dangling).unwrap()).is_err());
        for bad in ["a.*b", "**", "", "A"] {
            assert!(Pattern::parse(bad).is_err());
        }
    }
}
