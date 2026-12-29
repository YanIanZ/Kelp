//! Process-local gameplay sessions. Only the server supplies credential records.
use comfort::prelude::*;
use std::time::Instant;

const TTL_MS: u64 = 900_000;
/// Time from a login in the browser until the game connects.
#[cfg(unix)]
const TICKET_MS: u64 = 2 * 60_000;

pub struct Sessions {
    passwords: PasswordVault,
    vault: AuthGuardVault,
    epoch: Instant,
    /// Lets tests move the clock forward.
    #[cfg(test)]
    pub(crate) ahead: u64,
}

fn invalid() -> ComfortError {
    ComfortError::unauthorized("invalid credentials or session")
}

fn bearer(token: &SecretValue) -> ComfortResult<&str> {
    let bytes = token.expose_bytes();
    if bytes.len() > 128 {
        return Err(invalid());
    }
    std::str::from_utf8(bytes).map_err(|_| invalid())
}

/// Compares secrets without telling by the time taken where they differ.
#[cfg(unix)]
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

impl Sessions {
    /// Comfort enforces a minimum capacity of 64.
    pub fn new(capacity: usize) -> ComfortResult<Self> {
        if capacity < 64 {
            return Err(ComfortError::config("session capacity must be at least 64"));
        }
        Ok(Self {
            passwords: PasswordVault::default(),
            vault: AuthGuardVault::new(capacity),
            epoch: Instant::now(),
            #[cfg(test)]
            ahead: 0,
        })
    }

    fn now(&self) -> u64 {
        let now = self.epoch.elapsed().as_millis() as u64;
        #[cfg(test)]
        let now = now + self.ahead;
        now
    }

    /// The account and PHC hash must come from the same trusted storage row.
    /// Blocking password verification belongs on a dedicated authentication worker.
    pub fn login(
        &mut self,
        account: AccountId,
        stored_phc: &str,
        password: &SecretValue,
    ) -> ComfortResult<SecretValue> {
        self.passwords
            .verify_password(password, stored_phc)
            .map_err(|_| invalid())?;
        self.issue_verified(account)
    }

    pub(crate) fn issue_verified(&mut self, account: AccountId) -> ComfortResult<SecretValue> {
        let now = self.now();
        self.vault.revoke_all_for_account(account, now);
        self.vault
            .issue_session(account, vec![Role::Player], TTL_MS, now)
    }

    /// A ticket for one connection that is about to begin. Once used it is extended like
    /// any other session of a connected player.
    #[cfg(unix)]
    pub(crate) fn issue_ticket(&mut self, account: AccountId) -> ComfortResult<SecretValue> {
        let now = self.now();
        self.vault.revoke_all_for_account(account, now);
        self.vault
            .issue_session(account, vec![Role::Player], TICKET_MS, now)
    }

    #[cfg(unix)]
    pub(crate) fn revoke_account(&mut self, account: AccountId) {
        self.vault.revoke_all_for_account(account, self.now());
    }

    pub fn authorize(
        &self,
        token: &SecretValue,
        permission: Permission,
    ) -> ComfortResult<AccountId> {
        self.vault
            .authorize(bearer(token)?, permission, self.now())
            .map(|p| p.account_id)
            .map_err(|_| invalid())
    }

    /// Rotate once without extending the original login deadline.
    pub fn reconnect(&mut self, token: &SecretValue) -> ComfortResult<SecretValue> {
        self.reconnect_at(token, self.now())
    }

    fn reconnect_at(&mut self, token: &SecretValue, now: u64) -> ComfortResult<SecretValue> {
        let raw = bearer(token)?;
        let p = self
            .vault
            .authorize(raw, Permission::GameplayConnect, now)
            .map_err(|_| invalid())?;
        // Comfort rounds shorter TTLs up to one second.
        if p.expires_at_ms - now < 1_000 {
            return Err(invalid());
        }
        self.vault.rotate_session(raw, p.expires_at_ms - now, now)
    }

    /// Replaces the session of a connected player once half of its time is over. Fails
    /// if the session was revoked or has expired, so neither can be undone this way.
    pub(crate) fn extend(&mut self, token: &SecretValue) -> ComfortResult<Option<SecretValue>> {
        let (raw, now) = (bearer(token)?, self.now());
        let p = self
            .vault
            .authorize(raw, Permission::GameplayConnect, now)
            .map_err(|_| invalid())?;
        if p.expires_at_ms - now > TTL_MS / 2 {
            return Ok(None);
        }
        // The old session stays valid if this fails, and the next step tries again.
        Ok(self.vault.rotate_session(raw, TTL_MS, now).ok())
    }

    pub fn logout(&mut self, token: &SecretValue) -> ComfortResult<bool> {
        self.vault.revoke_token(bearer(token)?, self.now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_lifecycle() -> ComfortResult<()> {
        assert!(Sessions::new(63).is_err());
        let mut sessions = Sessions::new(64)?;
        let account = AccountId::new(7).unwrap();
        let password = SecretValue::new(b"synthetic passphrase".to_vec());
        let phc = sessions.passwords.hash_password(&password)?;
        let first = sessions.login(account, &phc, &password)?;
        let wrong = SecretValue::new(b"incorrect".to_vec());
        assert!(sessions.login(account, &phc, &wrong).is_err());
        let connect = Permission::GameplayConnect;
        assert_eq!(sessions.authorize(&first, connect)?, account);
        for denied in [
            Permission::ModModerate,
            Permission::AdminMetricsRead,
            Permission::AdminFirewallManage,
            Permission::AdminCertReload,
            Permission::AdminShieldOverride,
        ] {
            assert!(sessions.authorize(&first, denied).is_err());
        }
        let second = sessions.login(account, &phc, &password)?;
        assert!(sessions.authorize(&first, connect).is_err());
        let third = sessions.reconnect(&second)?;
        assert!(sessions.reconnect(&second).is_err());
        assert!(!sessions.logout(&second)?);
        assert_eq!(sessions.authorize(&third, connect)?, account);
        assert!(sessions.logout(&third)?);
        assert!(sessions.authorize(&third, connect).is_err());
        Ok(())
    }

    #[test]
    fn rotation_preserves_expiry() -> ComfortResult<()> {
        let mut sessions = Sessions::new(64)?;
        let token = sessions.vault.issue_session(
            AccountId::new(1).unwrap(),
            vec![Role::Player],
            TTL_MS,
            sessions.now(),
        )?;
        let deadline = sessions
            .vault
            .authenticate(bearer(&token)?, sessions.now())?
            .expires_at_ms;
        assert!(sessions.reconnect_at(&token, deadline - 999).is_err());
        let fresh = sessions.reconnect_at(&token, deadline - 1_000)?;
        assert_eq!(
            sessions
                .vault
                .authenticate(bearer(&fresh)?, sessions.now())?
                .expires_at_ms,
            deadline
        );
        assert!(sessions
            .vault
            .authenticate(bearer(&fresh)?, deadline)
            .is_err());
        assert!(sessions.reconnect(&fresh).is_err());
        for bytes in [vec![255], vec![0; 129], b"malformed".to_vec()] {
            assert!(sessions
                .authorize(&SecretValue::new(bytes), Permission::GameplayConnect)
                .is_err());
        }
        Ok(())
    }
}
