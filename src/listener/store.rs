//! Explicit opt-in. An unavailable configured database never falls back to files.
use super::*;

pub(super) enum Store {
    Files(std::path::PathBuf),
    #[cfg(feature = "postgres")]
    Postgres(tokio_postgres::Client),
}

impl Store {
    pub(super) async fn open(root: &Path) -> Result<Self> {
        let Some(socket) = std::env::var_os("KELP_PG_SOCKET") else {
            return Ok(Self::Files(root.to_owned()));
        };
        #[cfg(not(feature = "postgres"))]
        {
            let _ = socket;
            Err("KELP_PG_SOCKET requires the postgres feature".into())
        }
        #[cfg(feature = "postgres")]
        {
            let path = Path::new(&socket);
            if !path.is_absolute() || !path.is_dir() {
                return Err("expected a trusted PostgreSQL socket directory".into());
            }
            let user = std::env::var("PGUSER")?;
            let mut config = tokio_postgres::Config::new();
            config
                .host_path(path)
                .user(&user)
                .dbname("kelp_qa")
                .options("-c statement_timeout=4000 -c lock_timeout=2000");
            let (client, connection) =
                timeout(DEADLINE, config.connect(tokio_postgres::NoTls)).await??;
            tokio::spawn(async move {
                let _ = connection.await;
            });
            timeout(
                DEADLINE,
                client.query_one("SELECT version FROM kelp.migration WHERE version=2", &[]),
            )
            .await??;
            Ok(Self::Postgres(client))
        }
    }

    pub(super) async fn name(&self, id: AccountId) -> Result<String> {
        match self {
            Self::Files(root) => {
                let root = root.clone();
                Ok(
                    tokio::task::spawn_blocking(move || accounts::account_name(&root, id))
                        .await??,
                )
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => {
                let id = i64::try_from(id.get())?;
                Ok(db
                    .query_one(
                        "SELECT COALESCE(display_name,username) FROM kelp.account WHERE id=$1",
                        &[&id],
                    )
                    .await?
                    .try_get(0)?)
            }
        }
    }

    pub(super) async fn authenticate(
        &self,
        register: bool,
        name: String,
        password: SecretValue,
        worker: &Arc<Semaphore>,
    ) -> Result<Option<Verified>> {
        let index_name = accounts::key(&name)?;
        let permit = worker.clone().try_acquire_owned()?;
        match self {
            Self::Files(root) => {
                let root = root.clone();
                Ok(
                    tokio::task::spawn_blocking(move || -> ComfortResult<Option<Verified>> {
                        let _permit = permit;
                        if register {
                            accounts::register(&root, &name, &password)?;
                            return Ok(None);
                        }
                        let (id, phc, display) = accounts::lookup_record(&root, &index_name)?;
                        PasswordVault::default().verify_password(&password, &phc)?;
                        Ok(Some(Verified(id, display)))
                    })
                    .await??,
                )
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) if register => {
                let hash = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    PasswordVault::default().hash_password(&password)
                })
                .await??;
                db.execute(
                    "WITH new_account AS (
                    INSERT INTO kelp.account(username,password_phc,display_name) VALUES ($1,$2,$3) RETURNING id
                ) INSERT INTO kelp.player(id) SELECT id FROM new_account",
                    &[&index_name, &hash, &name],
                )
                .await?;
                Ok(None)
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => {
                let row = db
                    .query_one(
                        "SELECT id,password_phc,COALESCE(display_name,username) FROM kelp.account WHERE username=$1",
                        &[&index_name],
                    )
                    .await?;
                let raw: i64 = row.try_get(0)?;
                let id = AccountId::new(u64::try_from(raw)?).ok_or("invalid account")?;
                let hash: String = row.try_get(1)?;
                let name: String = row.try_get(2)?;
                tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    PasswordVault::default().verify_password(&password, &hash)
                })
                .await??;
                Ok(Some(Verified(id, name)))
            }
        }
    }
}
