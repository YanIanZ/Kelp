//! Accounts, checkpoints and dialog styles, one private file each.
use super::*;
use tokio::task::JoinHandle;

#[derive(Clone)]
pub(super) struct Store(pub(super) std::path::PathBuf);

/// Whether a password did not fit, as opposed to a store that is busy or broken.
pub(super) fn is_wrong_password(error: &(dyn std::error::Error + 'static)) -> bool {
    error.downcast_ref::<ComfortError>().is_some_and(|e| {
        e.kind() == ErrorKind::Unauthorized && e.message() == "invalid credentials"
    })
}

/// Item IDs and counts.
pub(super) type Bag = Vec<(u16, u16)>;

impl Store {
    pub(super) fn open(root: &Path) -> Result<Self> {
        // Starting without that database would look as if every account was gone.
        if std::env::var_os("KELP_PG_SOCKET").is_some() {
            return Err("KELP_PG_SOCKET: PostgreSQL is no longer supported".into());
        }
        Ok(Self(root.to_owned()))
    }
    /// Runs file access on a thread that may wait for the disk.
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Path) -> T + Send + 'static,
    ) -> Result<T> {
        let root = self.0.clone();
        Ok(tokio::task::spawn_blocking(move || work(&root)).await?)
    }

    pub(super) async fn name(&self, id: AccountId) -> Result<String> {
        Ok(self
            .run(move |root| accounts::account_name(root, id))
            .await??)
    }
    /// Whether an account has this name. An error of the store is an error, so nobody hears
    /// that an account is missing only because it could not be read.
    pub(super) async fn exists(&self, name: &str) -> Result<bool> {
        let file = format!("user-{}", accounts::key(name)?);
        Ok(self.run(move |root| root.join(file).try_exists()).await??)
    }
    /// Account and display name for a name typed by a player.
    pub(super) async fn find(&self, name: &str) -> Result<Option<(AccountId, String)>> {
        let key = accounts::key(name)?;
        let found = self.run(move |root| accounts::lookup_record(root, &key).ok());
        Ok(found.await?.map(|(id, _, name)| (id, name)))
    }

    pub(super) async fn authenticate(
        &self,
        register: bool,
        name: String,
        password: SecretValue,
        worker: &Arc<Semaphore>,
    ) -> Result<Option<Verified>> {
        let key = accounts::key(&name)?;
        let permit = worker.clone().try_acquire_owned()?;
        let work = move |root: &Path| -> ComfortResult<Option<Verified>> {
            let _permit = permit;
            if register {
                accounts::register(root, &name, &password)?;
                return Ok(None);
            }
            let (id, phc, display) = accounts::lookup_record(root, &key)?;
            PasswordVault::default().verify_password(&password, &phc)?;
            Ok(Some(Verified(id, display)))
        };
        Ok(self.run(work).await??)
    }

    pub(super) async fn checkpoint(&self, id: AccountId) -> Result<Option<Checkpoint>> {
        let read = self.run(move |root| accounts::read_checkpoint(root, id));
        let Some((name, x, floor)) = read.await?? else {
            return Ok(None);
        };
        if !(1..=24).contains(&name.len())
            || !name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return Err("invalid checkpoint name".into());
        }
        Ok(Some(Checkpoint {
            world: WorldId::parse(name)?,
            x,
            floor,
        }))
    }
    /// Begins to store a checkpoint. The task tells whether it was.
    pub(super) fn save_checkpoint(&self, id: AccountId, point: &Checkpoint) -> JoinHandle<bool> {
        let root = self.0.clone();
        let body = format!("{}:{}:{}", point.world.as_str(), point.x, point.floor);
        tokio::task::spawn_blocking(move || accounts::write_checkpoint(&root, id, &body).is_ok())
    }

    pub(super) async fn style(&self, id: AccountId) -> Result<dialogs::Style> {
        let read = self.run(move |root| accounts::read_private(root, id, "dialogs"));
        let raw = read.await??.map(String::from_utf8).transpose()?;
        Ok(raw
            .as_deref()
            .and_then(dialogs::Style::decode)
            .unwrap_or_default())
    }
    /// Begins to store a style. The task tells whether it was.
    pub(super) fn save_style(&self, id: AccountId, body: String) -> JoinHandle<bool> {
        let root = self.0.clone();
        tokio::task::spawn_blocking(move || {
            accounts::replace_private(&root, id, "dialogs", body.as_bytes()).is_ok()
        })
    }
}
