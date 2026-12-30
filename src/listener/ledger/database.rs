//! Where the ledger is on disk, and how one of an earlier build gets there.
//!
//! `database/kelp.redb` is the only store of value. `ledger.format` says so to every
//! build, also to earlier ones, which stop at a number they do not know. The file log
//! `ledger.wal` of those builds is never changed and never used beside the database.
use super::super::Result;
use super::{audit, Backend, Ledger, Options};
use crate::base::{ComfortError, ComfortResult, WorldId};
use crate::storage::{Repository, Version};
use crate::worlds::World;
use comfort::prelude::{RedbConfig, RedbStorage, WalStorage};
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// 1 to 3: file logs of earlier builds. 4: redb.
const FORMAT: u32 = 4;
const MARK: &str = "ledger.format";
const LOG: &str = "ledger.wal";
/// Comfort stops accepting writes when the file reaches this size. Its audit table
/// grows with every write and is never cut, so the default of 1 GiB is too little.
const MAX_BYTES: u64 = 64 << 30;
/// Most that Comfort imports.
const MAX_LOG: u64 = 256 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Missing,
    Log(u32),
    /// The log was checked and is being taken over.
    Moving,
    Database,
}

pub(super) fn file(root: &Path) -> PathBuf {
    root.join("database/kelp.redb")
}

fn io(error: std::io::Error) -> ComfortError {
    ComfortError::storage(error.to_string())
}
fn sync(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

fn mark(root: &Path) -> Result<Mark> {
    let text = match std::fs::read_to_string(root.join(MARK)) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Mark::Missing),
        Err(error) => return Err(error.into()),
    };
    // Earlier builds cannot read the second word either, so they refuse as well.
    if text.trim() == format!("{FORMAT} moving") {
        return Ok(Mark::Moving);
    }
    match text.trim().parse::<u32>() {
        Ok(FORMAT) => Ok(Mark::Database),
        Ok(n) if n > FORMAT => {
            Err(format!("ledger has format {n}, this build knows {FORMAT}").into())
        }
        Ok(n) => Ok(Mark::Log(n)),
        Err(_) => Err("invalid ledger.format".into()),
    }
}

fn set_mark(root: &Path, text: &str) -> std::io::Result<()> {
    let partial = root.join("ledger.format.partial");
    let mut file = File::create(&partial)?;
    writeln!(file, "{text}")?;
    file.sync_all()?;
    std::fs::rename(partial, root.join(MARK))?;
    sync(root)
}

fn has_log(root: &Path) -> std::io::Result<bool> {
    match root.join(LOG).metadata() {
        Ok(meta) => Ok(meta.len() > 0),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn make_directory(root: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    match std::fs::DirBuilder::new()
        .mode(0o700)
        .create(root.join("database"))
    {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error),
        _ => sync(root),
    }
}

pub(super) fn config(path: PathBuf) -> RedbConfig {
    RedbConfig {
        path,
        max_bytes: MAX_BYTES,
        ..RedbConfig::default()
    }
}

/// Opens the database, or creates it where there was never a ledger. A database that
/// is gone is an error, because an empty one in its place would look like a reset.
pub(super) async fn open(root: &Path) -> Result<Backend> {
    let path = file(root);
    let exists = path.try_exists()?;
    let state = mark(root)?;
    let store = match (state, exists) {
        (Mark::Database, true) => RedbStorage::open_existing(config(path)).await?,
        (Mark::Database, false) => {
            return Err("database/kelp.redb is missing, restore it from a backup".into())
        }
        (Mark::Moving, _) => {
            return Err("a migration was interrupted, run 'dev ledger-migrate' again".into())
        }
        (Mark::Missing | Mark::Log(_), _) if has_log(root)? => {
            return Err(
                "ledger.wal is from an earlier build, run 'dev ledger-migrate --root DIR'".into(),
            )
        }
        // Without a log, a database without a mark is one that was just created.
        (Mark::Missing | Mark::Log(_), _) => {
            make_directory(root)?;
            let store = RedbStorage::open(config(path)).await?;
            set_mark(root, &FORMAT.to_string())?;
            store
        }
    };
    Ok(Backend::Redb(store))
}

/// A directory of our own that is removed afterwards.
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> ComfortResult<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let n = crate::accounts::random_id()?.get();
        let dir = std::env::temp_dir().join(format!("kelp-ledger-{n:016x}"));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(io)?;
        Ok(Self(dir))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A ledger from a copy, so the original is never changed. A running server may write
/// while a database is copied, so stop it first or use a backup.
async fn copied(path: &Path, dir: &Scratch) -> ComfortResult<Ledger> {
    let mut magic = [0; 4];
    let read = File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic));
    read.map_err(io)?;
    let backend = if &magic == b"redb" {
        let copy = dir.0.join("copy.redb");
        std::fs::copy(path, &copy).map_err(io)?;
        Backend::Redb(RedbStorage::open_existing(config(copy)).await?)
    } else {
        let copy = dir.0.join("copy.wal");
        std::fs::copy(path, &copy).map_err(io)?;
        Backend::Log(Box::new(WalStorage::open_wal(copy)?))
    };
    Ledger::start(backend, Options::default()).await
}

pub(crate) async fn inspect(path: &Path) -> ComfortResult<String> {
    let dir = Scratch::new()?;
    audit(&copied(path, &dir).await?).await
}

/// One world with everything that was confirmed, also what is only in the journal.
pub(crate) async fn export(path: &Path, id: &WorldId) -> ComfortResult<World> {
    let dir = Scratch::new()?;
    let ledger = copied(path, &dir).await?;
    let state = ledger.state.lock().await;
    let live = state.worlds.get(id);
    live.map(|l| l.world.clone())
        .ok_or_else(|| ComfortError::not_found(format!("no world {id}")))
}

/// Stores a copy of `world` under a name that is not taken. The server must be stopped,
/// which the lock on the database ensures. Owner, rights, containers and seeds are left
/// out, because a file can be imported any number of times.
pub(crate) async fn import(root: &Path, world: &World, id: &WorldId) -> Result<()> {
    if mark(root)? != Mark::Database {
        return Err("start the server once before importing worlds".into());
    }
    let backend = open(root).await?;
    let result = add(&backend, world, id).await;
    // Also after a refusal, so that the next command finds the database unlocked.
    if let Backend::Redb(store) = backend {
        store.shutdown().await?;
    }
    Ok(result?)
}
async fn add(backend: &Backend, world: &World, id: &WorldId) -> ComfortResult<()> {
    let repo = Repository::new(backend.kv());
    if repo.load_world(id).await?.is_some() {
        return Err(ComfortError::conflict(format!("{id} exists already")));
    }
    let copy = world.duplicate(id.clone());
    repo.save_world(&copy, Version::NEW).await.map(drop)
}

/// Moves a ledger of an earlier build into the database. Without `apply` it only shows
/// what would be moved. Everything is tried and compared on copies before.
pub(crate) async fn migrate(root: &Path, apply: bool) -> Result<String> {
    let (log, target) = (root.join(LOG), file(root));
    let state = mark(root)?;
    if state == Mark::Database {
        return Err("this ledger is a database already".into());
    }
    if !has_log(root)? {
        return Err("there is no ledger.wal to move".into());
    }
    if state == Mark::Moving && target.try_exists()? {
        // Published after every check, only the mark was not written.
        let report = inspect(&target).await?;
        if apply {
            set_mark(root, &FORMAT.to_string())?;
        }
        return Ok(report);
    }
    if target.try_exists()? {
        return Err("ledger.wal and database/kelp.redb both exist, remove neither, ask".into());
    }
    let dir = Scratch::new()?;
    // Folded by a server that knows the old file, so a torn end of the log is repaired
    // the same way as at a start. Comfort refuses to import one.
    let copy = dir.0.join("copy.wal");
    std::fs::copy(&log, &copy)?;
    let before = {
        let store = Backend::Log(Box::new(WalStorage::open_wal(&copy)?));
        let ledger = Ledger::start(store, Options::default()).await?;
        ledger.close().await?;
        audit(&ledger).await?
    };
    let tried = dir.0.join("tried.redb");
    RedbStorage::import_wal(copy.clone(), tried.clone(), MAX_LOG).await?;
    let after = inspect(&tried).await?;
    if before != after {
        return Err("the database differs from the log, nothing was changed".into());
    }
    if apply {
        make_directory(root)?;
        // From here on neither an earlier build nor this one starts until it is done.
        set_mark(root, &format!("{FORMAT} moving"))?;
        RedbStorage::import_wal(copy, target, MAX_LOG).await?;
        set_mark(root, &FORMAT.to_string())?;
    }
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{order, who, Dir};
    use super::*;

    /// A log as an earlier build leaves it after a crash.
    async fn old_ledger(dir: &Dir) -> Result<String> {
        let store = WalStorage::open_wal(dir.0.join(LOG))?;
        let ledger = Ledger::start(Backend::Log(Box::new(store)), Options::default()).await?;
        for page in 1..4 {
            for n in 1..3 {
                ledger.purchase(who(n), order(page, 1, 1, 7)).await?;
            }
        }
        std::fs::write(dir.0.join(MARK), "3\n")?;
        Ok(audit(&ledger).await?)
    }
    /// Without the revision, which counts how often the ledger was opened.
    fn content(report: &str) -> Vec<&str> {
        report.lines().skip(1).collect()
    }

    #[tokio::test]
    async fn an_old_ledger_is_moved_only_on_request_and_stays_as_it_was() -> Result<()> {
        let dir = Dir::new();
        let wanted = old_ledger(&dir).await?;
        let log = std::fs::read(dir.0.join(LOG))?;
        let refused = open(&dir.0).await.err().ok_or("opened")?.to_string();
        assert!(refused.contains("ledger-migrate"), "{refused}");
        assert!(!file(&dir.0).exists());
        // Trying it changes nothing.
        let tried = migrate(&dir.0, false).await?;
        assert_eq!(content(&tried), content(&wanted));
        assert_eq!(mark(&dir.0)?, Mark::Log(3));
        assert!(!file(&dir.0).exists());

        assert_eq!(migrate(&dir.0, true).await?, tried);
        assert_eq!(mark(&dir.0)?, Mark::Database);
        assert_eq!(std::fs::read(dir.0.join(LOG))?, log, "the old file is kept");
        let ledger = dir.open_with(Options::default()).await;
        assert_eq!(content(&audit(&ledger).await?), content(&wanted));
        // A purchase that was stored in the log is still known and not repeated.
        let credits = ledger.bag(who(1)).await?.1;
        ledger.purchase(who(1), order(3, 1, 1, 7)).await?;
        assert_eq!(ledger.bag(who(1)).await?.1, credits);
        assert!(migrate(&dir.0, true).await.is_err(), "only once");
        Ok(())
    }

    #[tokio::test]
    async fn an_interrupted_move_blocks_every_start_until_it_is_finished() -> Result<()> {
        // Stopped before the database was there, and after.
        for published in [false, true] {
            let dir = Dir::new();
            let wanted = old_ledger(&dir).await?;
            if published {
                migrate(&dir.0, true).await?;
            }
            set_mark(&dir.0, "4 moving")?;
            // What earlier builds do with it.
            let text = std::fs::read_to_string(dir.0.join(MARK))?;
            assert!(text.trim().parse::<u32>().is_err());
            assert!(open(&dir.0).await.is_err());
            let done = migrate(&dir.0, true).await?;
            assert_eq!(content(&done), content(&wanted));
            dir.open_with(Options::default()).await;
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_torn_log_is_repaired_and_a_missing_database_is_not_replaced() -> Result<()> {
        let dir = Dir::new();
        let wanted = old_ledger(&dir).await?;
        let mut log = std::fs::OpenOptions::new()
            .append(true)
            .open(dir.0.join(LOG))?;
        log.write_all(b"{\"torn\":")?;
        drop(log);
        let moved = migrate(&dir.0, true).await?;
        assert_eq!(content(&moved), content(&wanted));
        std::fs::remove_file(file(&dir.0))?;
        let error = open(&dir.0).await.err().ok_or("opened")?.to_string();
        assert!(error.contains("missing"), "{error}");
        assert!(!file(&dir.0).exists());
        for bad in ["5", "x"] {
            std::fs::write(dir.0.join(MARK), bad)?;
            assert!(open(&dir.0).await.is_err() && migrate(&dir.0, true).await.is_err());
        }
        Ok(())
    }

    #[tokio::test]
    async fn worlds_leave_with_everything_and_come_back_without_value() -> Result<()> {
        let dir = Dir::new();
        let (a, b) = (WorldId::parse("HARBOR")?, WorldId::parse("COPY")?);
        let empty = crate::worlds::World::new(b.clone(), crate::base::Dimensions::new(9, 9)?);
        assert!(import(&dir.0, &empty, &b).await.is_err(), "no server yet");
        let ledger = dir.open_with(Options::default()).await;
        ledger.create_later(&a, (100, 60), Some(who(1))).await?;
        ledger.created(true).await;
        ledger.shut().await?;
        let world = export(&file(&dir.0), &a).await?;
        assert_eq!(world.access().owner(), Some(who(1)));
        assert!(export(&file(&dir.0), &b).await.is_err());
        // A world that exists is never replaced, not even by a newer copy.
        assert!(import(&dir.0, &world, &a).await.is_err());
        let ledger = dir.open_with(Options::default()).await;
        assert!(!ledger.knows(&b).await);
        ledger.shut().await?;
        import(&dir.0, &world, &b).await?;
        let ledger = dir.open_with(Options::default()).await;
        assert!(
            import(&dir.0, &world, &b).await.is_err(),
            "server is running"
        );
        assert!(ledger.knows(&a).await && ledger.knows(&b).await);
        assert_eq!(ledger.owners().await, [(a, who(1))]);
        Ok(())
    }

    #[tokio::test]
    async fn a_new_directory_gets_a_private_database() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new();
        drop(dir.open_with(Options::default()).await);
        let mode = |p: &Path| p.metadata().map(|m| m.permissions().mode() & 0o777);
        assert_eq!(mode(&file(&dir.0))?, 0o600);
        assert_eq!(mode(&dir.0.join("database"))?, 0o700);
        // As after a crash between creating the database and noting it.
        std::fs::remove_file(dir.0.join(MARK))?;
        dir.open_with(Options::default()).await;
        assert_eq!(mark(&dir.0)?, Mark::Database);
        Ok(())
    }
}
