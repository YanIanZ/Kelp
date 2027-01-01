//! Accounts, checkpoints and dialog styles. They are records in the database of the ledger.
use super::ledger::Records;
use super::*;
use crate::players::Persona;
use crate::social::Mailbox;
use crate::storage::{Account, Point};
use tokio::sync::OwnedSemaphorePermit;
use tokio::task::JoinHandle;

#[derive(Clone)]
pub(super) struct Store(pub(super) Records);

/// Whether a password did not fit, as opposed to a store that is busy or broken.
pub(super) fn is_wrong_password(error: &(dyn std::error::Error + 'static)) -> bool {
    error.downcast_ref::<ComfortError>().is_some_and(|e| {
        e.kind() == ErrorKind::Unauthorized && e.message() == "invalid credentials"
    })
}

/// Item IDs and counts.
pub(super) type Bag = Vec<(u16, u16)>;

/// Hashing takes long, so it has a thread of its own. The permit is held until it has
/// ended, even if nobody waits for the result any more.
async fn hashing<T: Send + 'static>(
    permit: &Option<Arc<OwnedSemaphorePermit>>,
    work: impl FnOnce(PasswordVault) -> ComfortResult<T> + Send + 'static,
) -> Result<T> {
    let permit = permit.clone();
    let task = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work(PasswordVault::default())
    });
    Ok(task.await??)
}

impl Store {
    pub(super) async fn name(&self, id: AccountId) -> Result<String> {
        let name = self.0.hold()?.repo().account_name(id).await?;
        Ok(name.ok_or("no such account")?)
    }
    /// Whether an account has this name. An error of the store is an error, so nobody hears
    /// that an account is missing only because it could not be read.
    pub(super) async fn exists(&self, name: &str) -> Result<bool> {
        Ok(self.find(name).await?.is_some())
    }
    /// Account and display name for a name typed by a player.
    pub(super) async fn find(&self, name: &str) -> Result<Option<(AccountId, String)>> {
        accounts::key(name)?;
        let found = self.0.hold()?.repo().account_named(name).await?;
        Ok(found.map(|(id, account)| (id, account.name)))
    }

    async fn register(
        &self,
        name: String,
        password: SecretValue,
        permit: &Option<Arc<OwnedSemaphorePermit>>,
    ) -> Result<AccountId> {
        accounts::key(&name)?;
        if !(12..=128).contains(&password.expose_bytes().len()) {
            return Err(ComfortError::validation("expected 12-128 password bytes").into());
        }
        let phc = hashing(permit, move |vault| vault.hash_password(&password)).await?;
        let id = accounts::random_id()?;
        let account = Account { name, phc };
        self.0.hold()?.repo().add_account(id, &account).await?;
        Ok(id)
    }

    pub(super) async fn authenticate(
        &self,
        register: bool,
        name: String,
        password: SecretValue,
        worker: &Arc<Semaphore>,
    ) -> Result<Option<Verified>> {
        let permit = Some(Arc::new(worker.clone().try_acquire_owned()?));
        if register {
            self.register(name, password, &permit).await?;
            return Ok(None);
        }
        accounts::key(&name)?;
        let found = self.0.hold()?.repo().account_named(&name).await?;
        let (id, Account { name, phc }) = found.ok_or("no such account")?;
        hashing(&permit, move |vault| vault.verify_password(&password, &phc)).await?;
        Ok(Some(Verified(id, name)))
    }

    pub(super) async fn checkpoint(&self, id: AccountId) -> Result<Option<Checkpoint>> {
        let Some(Point { world, x, floor }) = self.0.hold()?.repo().load_point(id).await? else {
            return Ok(None);
        };
        if !(1..=24).contains(&world.len())
            || !world
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return Err("invalid checkpoint name".into());
        }
        Ok(Some(Checkpoint {
            world: WorldId::parse(world)?,
            x,
            floor,
        }))
    }
    /// Begins to store a checkpoint. The task tells whether it was.
    pub(super) fn save_checkpoint(&self, id: AccountId, point: &Checkpoint) -> JoinHandle<bool> {
        let point = Point {
            world: point.world.as_str().into(),
            x: point.x,
            floor: point.floor,
        };
        let records = self.0.clone();
        tokio::spawn(async move {
            let Ok(held) = records.hold() else {
                return false;
            };
            let stored = held.repo().save_point(id, &point).await;
            stored.is_ok()
        })
    }

    pub(super) async fn style(&self, id: AccountId) -> Result<dialogs::Style> {
        let raw = self.0.hold()?.repo().load_style(id).await?;
        Ok(raw
            .as_deref()
            .and_then(dialogs::Style::decode)
            .unwrap_or_default())
    }
    /// Begins to store a style. The task tells whether it was.
    pub(super) fn save_style(&self, id: AccountId, body: String) -> JoinHandle<bool> {
        let records = self.0.clone();
        tokio::spawn(async move {
            let Ok(held) = records.hold() else {
                return false;
            };
            let stored = held.repo().save_style(id, &body).await;
            stored.is_ok()
        })
    }

    pub(super) async fn persona(&self, id: AccountId) -> Result<Persona> {
        Ok(self.0.hold()?.repo().load_persona(id).await?)
    }
    /// Begins to store a persona. The task tells whether it was.
    pub(super) fn save_persona(&self, id: AccountId, persona: Persona) -> JoinHandle<bool> {
        let records = self.0.clone();
        tokio::spawn(async move {
            let Ok(held) = records.hold() else {
                return false;
            };
            let stored = held.repo().save_persona(id, &persona).await;
            stored.is_ok()
        })
    }

    pub(super) async fn mailbox(&self, id: AccountId) -> Result<Mailbox> {
        Ok(self.0.hold()?.repo().load_mailbox(id).await?)
    }
    /// Begins to change a mailbox.
    pub(super) fn change_mailbox(
        &self,
        id: AccountId,
        change: impl Fn(&mut Mailbox) -> ComfortResult<()> + Send + Sync + 'static,
    ) -> JoinHandle<ComfortResult<()>> {
        let records = self.0.clone();
        tokio::spawn(async move {
            let held = records.hold()?;
            let done = held.repo().change_mailbox(id, change).await;
            done
        })
    }

    /// The browser logins of the time before a restart.
    pub(super) async fn logins(&self) -> Result<Option<String>> {
        Ok(self.0.hold()?.repo().load_logins().await?)
    }
    pub(super) async fn save_logins(&self, logins: &str) -> Result<()> {
        Ok(self.0.hold()?.repo().save_logins(logins).await?)
    }

    /// Registers players for a test.
    #[cfg(test)]
    pub(super) async fn with<const N: usize>(
        ledger: &ledger::Ledger,
        names: [&str; N],
    ) -> Result<(Self, [AccountId; N])> {
        let store = Self(ledger.records());
        let mut ids = Vec::new();
        for name in names {
            let known = store.find(name).await?.map(|(id, _)| id);
            let password = SecretValue::new(b"synthetic passphrase".to_vec());
            ids.push(match known {
                Some(id) => id,
                None => store.register(name.into(), password, &None).await?,
            });
        }
        Ok((store, ids.try_into().map_err(|_| "names")?))
    }
}
