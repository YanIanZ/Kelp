//! Explicit opt-in. An unavailable configured database never falls back to files.
use super::*;
use tokio::task::JoinHandle;

pub(super) enum Store {
    Files(std::path::PathBuf),
    #[cfg(feature = "postgres")]
    Postgres(Arc<tokio_postgres::Client>),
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
                client.query_one("SELECT version FROM kelp.migration WHERE version=6", &[]),
            )
            .await??;
            Ok(Self::Postgres(Arc::new(client)))
        }
    }

    /// Whether a ledger was created earlier, in use now or not.
    pub(super) async fn has_ledger(&self, root: &Path) -> Result<bool> {
        match self {
            Self::Files(_) => Ok(root.join("ledger.wal").try_exists()?),
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => Ok(db
                .query_one("SELECT to_regclass('comfort_kv') IS NOT NULL", &[])
                .await?
                .try_get(0)?),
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

    /// Account and display name for a name typed by a player.
    pub(super) async fn find(&self, name: &str) -> Result<Option<(AccountId, String)>> {
        let index_name = accounts::key(name)?;
        match self {
            Self::Files(root) => {
                let root = root.clone();
                Ok(tokio::task::spawn_blocking(move || {
                    accounts::lookup_record(&root, &index_name)
                        .ok()
                        .map(|(id, _, name)| (id, name))
                })
                .await?)
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => db
                .query_opt(
                    "SELECT id,COALESCE(display_name,username) FROM kelp.account WHERE username=$1",
                    &[&index_name],
                )
                .await?
                .map(|row| {
                    let id = AccountId::new(u64::try_from(row.try_get::<_, i64>(0)?)?);
                    Ok((id.ok_or("invalid account")?, row.try_get(1)?))
                })
                .transpose(),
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

    /// Begins to store a checkpoint. The task tells whether it was.
    pub(super) fn save_checkpoint(&self, id: AccountId, point: &Checkpoint) -> JoinHandle<bool> {
        match self {
            Self::Files(root) => {
                let root = root.clone();
                let body = format!("{}:{}:{}", point.world.as_str(), point.x, point.floor);
                tokio::task::spawn_blocking(move || {
                    accounts::write_checkpoint(&root, id, &body).is_ok()
                })
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => {
                let (db, point) = (db.clone(), point.clone());
                tokio::spawn(async move {
                    let (Ok(id), Ok(x), Ok(floor)) = (
                        i64::try_from(id.get()),
                        i32::try_from(point.x),
                        i32::try_from(point.floor),
                    ) else {
                        return false;
                    };
                    db.execute("INSERT INTO kelp.checkpoint(player_id,world,tile_x,floor_y) VALUES($1,$2,$3,$4)
                        ON CONFLICT(player_id) DO UPDATE SET world=EXCLUDED.world,tile_x=EXCLUDED.tile_x,floor_y=EXCLUDED.floor_y",
                        &[&id,&point.world.as_str(),&x,&floor]).await.is_ok()
                })
            }
        }
    }
}

// Only catalog entries supported by the live listener can be restored.
// An empty record denotes a fresh account. Never discard unknown stacks.
pub(super) type Bag = Vec<(u16, u16)>;

fn decode_bag(bytes: Option<Vec<u8>>) -> Result<(Bag, i32, shop::History)> {
    let Some(bytes) = bytes else {
        return Ok((vec![], 100, shop::History::default()));
    };
    // Legacy QA bags contain only four-byte stacks.
    let mut history = shop::History::default();
    let (data, credits) = if bytes.starts_with(b"KBG2") {
        if bytes.len() < 32 {
            return Err("short supply record".into());
        }
        history = shop::History::decode(&bytes[8..32])?;
        (&bytes[32..], i32::from_le_bytes(bytes[4..8].try_into()?))
    } else if bytes.starts_with(b"KBG1") {
        let n = i32::from_le_bytes(bytes.get(4..8).ok_or("short wallet")?.try_into()?);
        (&bytes[8..], n)
    } else {
        (&bytes[..], 100)
    };
    if data.is_empty()
        || data.len() > 16
        || !data.len().is_multiple_of(4)
        || !(0..=100).contains(&credits)
    {
        return Err("invalid bag".into());
    }
    let rows = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|r| {
            (
                u16::from_le_bytes([r[0], r[1]]),
                u16::from_le_bytes([r[2], r[3]]),
            )
        })
        .collect();
    Ok((rows, credits, history))
}

impl Store {
    pub(super) async fn bag(&self, id: AccountId) -> Result<(Bag, i32, shop::History)> {
        let (mut rows, credits, history) = match self {
            Self::Files(root) => {
                let root = root.clone();
                decode_bag(
                    tokio::task::spawn_blocking(move || accounts::read_bag(&root, id)).await??,
                )?
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => {
                let data=db.query("SELECT p.store_credits,i.item_id,i.quantity,p.supply_history FROM kelp.player p LEFT JOIN kelp.inventory i ON p.id=i.owner_id WHERE p.id=$1 LIMIT 5",&[&i64::try_from(id.get())?]).await?;
                let credits = data.first().ok_or("missing player")?.get::<_, i32>(0);
                let history = shop::History::decode(data[0].get(3))?;
                let mut rows = Bag::new();
                for row in data {
                    if let Some(item) = row.get::<_, Option<i32>>(1) {
                        rows.push((item.try_into()?, row.get::<_, i32>(2).try_into()?));
                    }
                }
                (rows, credits, history)
            }
        };
        rows.sort_unstable();
        if rows.windows(2).any(|w| w[0].0 == w[1].0)
            || rows
                .iter()
                .any(|r| !matches!(r, (18 | 32, 1) | (2 | 10, 1..=200)))
        {
            return Err("unsupported inventory".into());
        }
        Ok((rows, credits, history))
    }

    pub(super) async fn save_bag(
        &self,
        id: AccountId,
        bag: Bag,
        debit: Option<(i32, i32, shop::History)>,
    ) -> Result<()> {
        match self {
            Self::Files(root) => {
                let root = root.clone();
                tokio::task::spawn_blocking(move || {
                    let fail = || ComfortError::storage("wallet mismatch");
                    let (_, mut balance, mut history) =
                        decode_bag(accounts::read_bag(&root, id)?).map_err(|_| fail())?;
                    if let Some((expected, cost, updated)) = debit {
                        if expected != balance || cost <= 0 || cost > balance {
                            return Err(fail());
                        }
                        balance -= cost;
                        history = updated;
                    }
                    let mut bytes = b"KBG2".to_vec();
                    bytes.extend_from_slice(&balance.to_le_bytes());
                    bytes.extend_from_slice(&history.encode());
                    for (item, n) in bag {
                        bytes.extend_from_slice(&item.to_le_bytes());
                        bytes.extend_from_slice(&n.to_le_bytes());
                    }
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
                let (expected, cost, history) = debit.unwrap_or_default();
                let encoded = history.encode();
                let changed=db.execute("WITH paid AS (
                    UPDATE kelp.player SET store_credits=store_credits-$5::int, supply_history=CASE WHEN $5=0 THEN supply_history ELSE $6::bytea END
                    WHERE id=$1 AND ($5=0 OR (store_credits=$4::int AND store_credits >= $5 AND $5>0)) RETURNING id
                ), removed AS (
                    DELETE FROM kelp.inventory WHERE owner_id IN (SELECT id FROM paid)
                    AND item_id IN (2,10,18,32) AND NOT(item_id=ANY($2::int[]))
                ) INSERT INTO kelp.inventory(owner_id,item_id,quantity)
                SELECT paid.id,item,qty FROM paid CROSS JOIN unnest($2::int[],$3::int[]) AS s(item,qty)
                ON CONFLICT(owner_id,item_id) DO UPDATE SET quantity=EXCLUDED.quantity",
                    &[&i64::try_from(id.get())?,&items,&counts,&expected,&cost,&&encoded[..]]).await?;
                if changed == 0 {
                    return Err("wallet mismatch".into());
                }
            }
        }
        Ok(())
    }
}

impl Store {
    pub(super) async fn style(&self, id: AccountId) -> Result<dialogs::Style> {
        let raw: Option<String> = match self {
            Self::Files(root) => {
                let root = root.clone();
                tokio::task::spawn_blocking(move || accounts::read_private(&root, id, "dialogs"))
                    .await??
                    .map(String::from_utf8)
                    .transpose()?
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => db
                .query_one(
                    "SELECT dialog_style FROM kelp.player WHERE id=$1",
                    &[&i64::try_from(id.get())?],
                )
                .await?
                .get(0),
        };
        Ok(raw
            .as_deref()
            .and_then(dialogs::Style::decode)
            .unwrap_or_default())
    }
    /// Begins to store a style. The task tells whether it was.
    pub(super) fn save_style(&self, id: AccountId, body: String) -> JoinHandle<bool> {
        match self {
            Self::Files(root) => {
                let root = root.clone();
                tokio::task::spawn_blocking(move || {
                    accounts::replace_private(&root, id, "dialogs", body.as_bytes()).is_ok()
                })
            }
            #[cfg(feature = "postgres")]
            Self::Postgres(db) => {
                let db = db.clone();
                tokio::spawn(async move {
                    let Ok(id) = i64::try_from(id.get()) else {
                        return false;
                    };
                    let sql = "UPDATE kelp.player SET dialog_style=$2 WHERE id=$1";
                    matches!(db.execute(sql, &[&id, &body]).await, Ok(1))
                })
            }
        }
    }
}

#[cfg(test)]
mod wallet_tests {
    use super::*;
    #[test]
    fn legacy_bags_and_wallet_bounds() -> Result<()> {
        let legacy = vec![18, 0, 1, 0, 32, 0, 1, 0];
        assert_eq!(
            decode_bag(Some(legacy.clone()))?,
            (vec![(18, 1), (32, 1)], 100, shop::History::default())
        );
        for balance in [-1i32, 0, 85, 101] {
            let mut data = b"KBG1".to_vec();
            data.extend_from_slice(&balance.to_le_bytes());
            data.extend_from_slice(&legacy);
            let decoded = decode_bag(Some(data));
            if (0..=100).contains(&balance) {
                assert_eq!(decoded?.1, balance)
            } else {
                assert!(decoded.is_err())
            }
        }
        assert!(decode_bag(Some(b"KBG1".to_vec())).is_err());
        Ok(())
    }
}
