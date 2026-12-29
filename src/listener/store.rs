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
                client.query_one("SELECT version FROM kelp.migration WHERE version=3", &[]),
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

impl Store {
    pub(super) async fn checkpoint(&self, id: AccountId) -> Result<Option<Checkpoint>> {
        let row: Option<(String, u32, u32)> = match self {
            Self::Files(root) => {
                let root = root.clone();
                tokio::task::spawn_blocking(move || accounts::read_checkpoint(&root, id)).await??
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => {
                let id = i64::try_from(id.get())?;
                match db
                    .query_opt(
                        "SELECT world,tile_x,floor_y FROM kelp.checkpoint WHERE player_id=$1",
                        &[&id],
                    )
                    .await?
                {
                    None => None,
                    Some(r) => Some((
                        r.try_get(0)?,
                        u32::try_from(r.try_get::<_, i32>(1)?)?,
                        u32::try_from(r.try_get::<_, i32>(2)?)?,
                    )),
                }
            }
        };
        let Some((name, x, floor)) = row else {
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

    pub(super) async fn save_checkpoint(&self, id: AccountId, point: &Checkpoint) -> Result<()> {
        match self {
            Self::Files(root) => {
                let root = root.clone();
                let body = format!("{}:{}:{}", point.world.as_str(), point.x, point.floor);
                tokio::task::spawn_blocking(move || accounts::write_checkpoint(&root, id, &body))
                    .await??;
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => {
                let id = i64::try_from(id.get())?;
                db.execute("INSERT INTO kelp.checkpoint(player_id,world,tile_x,floor_y) VALUES($1,$2,$3,$4)
                    ON CONFLICT(player_id) DO UPDATE SET world=EXCLUDED.world,tile_x=EXCLUDED.tile_x,floor_y=EXCLUDED.floor_y",
                    &[&id,&point.world.as_str(),&i32::try_from(point.x)?,&i32::try_from(point.floor)?]).await?;
            }
        }
        Ok(())
    }
}

// Only catalog entries supported by the live listener can be restored.
// An empty record denotes a fresh account. Never discard unknown stacks.
pub(super) type Bag = Vec<(u16, u16)>;

impl Store {
    pub(super) async fn bag(&self, id: AccountId) -> Result<Bag> {
        let mut rows = Bag::new();
        match self {
            Self::Files(root)=>{
                let root=root.clone();
                if let Some(bytes)=tokio::task::spawn_blocking(move ||accounts::read_bag(&root,id)).await?? {
                    if bytes.is_empty() || bytes.len()>16 || bytes.len()%4!=0 {return Err("invalid bag size".into())}
                    for r in bytes.as_chunks::<4>().0 {
                        rows.push((u16::from_le_bytes([r[0],r[1]]),u16::from_le_bytes([r[2],r[3]])));
                    }
                }
            }
            #[cfg(feature="postgres")]
            Self::Postgres(db)=>{
                for row in db.query("SELECT item_id,quantity FROM kelp.inventory WHERE owner_id=$1 ORDER BY item_id LIMIT 5",&[&i64::try_from(id.get())?]).await? {
                    rows.push((row.get::<_,i32>(0).try_into()?,row.get::<_,i32>(1).try_into()?));
                }
            }
        }
        rows.sort_unstable();
        if rows.windows(2).any(|w| w[0].0 == w[1].0)
            || rows
                .iter()
                .any(|r| !matches!(r, (18 | 32, 1) | (2 | 10, 1..=200)))
        {
            return Err("unsupported inventory".into());
        }
        Ok(rows)
    }

    pub(super) async fn save_bag(&self, id: AccountId, bag: Bag) -> Result<()> {
        match self {
            Self::Files(root) => {
                let root = root.clone();
                let bytes: Vec<_> = bag
                    .into_iter()
                    .flat_map(|(item, n)| [item, n])
                    .flat_map(u16::to_le_bytes)
                    .collect();
                tokio::task::spawn_blocking(move || {
                    accounts::replace_private(&root, id, "bag", &bytes)
                })
                .await??;
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => {
                let (items, counts): (Vec<i32>, Vec<i32>) = bag
                    .into_iter()
                    .map(|(a, b)| (i32::from(a), i32::from(b)))
                    .unzip();
                db.execute("WITH removed AS (
                    DELETE FROM kelp.inventory WHERE owner_id=$1 AND item_id IN (2,10,18,32) AND NOT(item_id=ANY($2::int[]))
                ) INSERT INTO kelp.inventory(owner_id,item_id,quantity)
                SELECT $1,item,qty FROM unnest($2::int[],$3::int[]) AS s(item,qty)
                ON CONFLICT(owner_id,item_id) DO UPDATE SET quantity=EXCLUDED.quantity",
                    &[&i64::try_from(id.get())?,&items,&counts]).await?;
            }
        }
        Ok(())
    }
}
