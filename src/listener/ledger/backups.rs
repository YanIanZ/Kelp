//! Copies of the whole database, made while the server runs, and how to go back to one.
//!
//! A backup is `kelp-TIME.redb` with a file of the same name that ends in `.json`. The second
//! has size and SHA-256 of the first and is written last. Without it a backup is unfinished.
use super::super::Result;
use super::database::{config, file, inspect, make_directory, open, set_mark, FORMAT};
use super::*;
use crate::accounts;
use comfort::storage::BackupManifest;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const MINUTE: u64 = 60_000;

fn io(error: std::io::Error) -> ComfortError {
    ComfortError::storage(error.to_string())
}

/// When and where a running server makes backups.
pub(in crate::listener) struct Backups {
    dir: PathBuf,
    every: u64,
    keep: usize,
    next: u64,
    task: Option<Task<PathBuf>>,
}

impl Backups {
    /// Reads `KELP_BACKUP_DIR`, `KELP_BACKUP_MINUTES` and `KELP_BACKUP_KEEP`.
    pub fn from_env(root: &Path) -> ComfortResult<Option<Self>> {
        let Some(dir) = std::env::var_os("KELP_BACKUP_DIR") else {
            return Ok(None);
        };
        let number = |name: &str, default: u64, allowed: std::ops::RangeInclusive<u64>| {
            let given = std::env::var(name).ok().map(|n| n.parse::<u64>().ok());
            let n = given
                .unwrap_or(Some(default))
                .filter(|n| allowed.contains(n));
            n.ok_or_else(|| {
                let (a, b) = (allowed.start(), allowed.end());
                ComfortError::config(format!("{name} has to be {a} to {b}"))
            })
        };
        let every = number("KELP_BACKUP_MINUTES", 60, 1..=1440)?;
        let keep = number("KELP_BACKUP_KEEP", 24, 1..=1000)?;
        Self::new(root, dir.into(), every * MINUTE, keep as usize).map(Some)
    }
    fn new(root: &Path, dir: PathBuf, every: u64, keep: usize) -> ComfortResult<Self> {
        // Password hashes are in it, so nobody else may look.
        let meta = std::fs::symlink_metadata(&dir).map_err(io)?;
        if !meta.is_dir() || meta.mode() & 0o077 != 0 {
            let text = "KELP_BACKUP_DIR has to be a directory that only you can open (mode 700)";
            return Err(ComfortError::config(text));
        }
        let real = |p: &Path| p.canonicalize().map_err(io);
        if real(&dir)?.starts_with(real(root)?) {
            let text = "KELP_BACKUP_DIR must not be inside the directory it protects";
            return Err(ComfortError::config(text));
        }
        Ok(Self {
            dir,
            every,
            keep,
            next: 0,
            task: None,
        })
    }

    /// Begins a backup when one is due, and tells about the last one. A failure costs only
    /// that backup. Players never wait for one.
    pub async fn step(&mut self, ledger: &Ledger, now: u64, wait: bool) {
        if let Some(mut task) = self.task.take() {
            if !wait && !task.is_finished() {
                self.task = Some(task);
                return;
            }
            match outcome(&mut task).await {
                Ok(path) => {
                    eprintln!("qa backup {}", path.display());
                    if let Err(e) = prune(&self.dir, self.keep) {
                        eprintln!("qa old backups stay: {}", e.message());
                    }
                }
                Err(e) => eprintln!("qa backup failed: {}", e.message()),
            }
        }
        if !wait && now >= self.next {
            self.next = now + self.every;
            let dir = self.dir.clone();
            self.task =
                Some(ledger.background(move |runtime, backend| {
                    runtime.block_on(write(backend, &dir, now))
                }));
        }
    }
}

fn manifest_of(backup: &Path) -> PathBuf {
    backup.with_extension("json")
}

async fn write(backend: &Backend, dir: &Path, now: u64) -> ComfortResult<PathBuf> {
    let Backend::Redb(store) = backend else {
        return Err(ComfortError::config("only a database can be backed up"));
    };
    let path = dir.join(format!("kelp-{now:013}.redb"));
    if path.try_exists().map_err(io)? {
        return Err(ComfortError::storage("a backup of this moment exists"));
    }
    let result = async {
        let manifest = store.backup(path.clone()).await?;
        let text = serde_json::to_vec_pretty(&manifest);
        let text = text.map_err(|_| ComfortError::internal("manifest"))?;
        let partial = path.with_extension("partial");
        let mut options = std::fs::OpenOptions::new();
        let options = options.write(true).create(true).truncate(true).mode(0o600);
        let mut out = options.open(&partial).map_err(io)?;
        out.write_all(&text).map_err(io)?;
        out.sync_all().map_err(io)?;
        std::fs::rename(&partial, manifest_of(&path)).map_err(io)?;
        let dir = std::fs::File::open(dir).map_err(io)?;
        dir.sync_all().map_err(io)
    };
    let result: ComfortResult<()> = result.await;
    if let Err(error) = result {
        // Half a backup only takes room, which may be what was missing.
        let _ = std::fs::remove_file(path.with_extension("partial"));
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
}

/// Finished backups, the oldest first. Other files are left alone.
fn all(dir: &Path) -> ComfortResult<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io)? {
        let path = entry.map_err(io)?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let time = name
            .strip_prefix("kelp-")
            .and_then(|n| n.strip_suffix(".redb"));
        let ours = time.is_some_and(|t| t.len() == 13 && t.bytes().all(|b| b.is_ascii_digit()));
        if ours && manifest_of(&path).is_file() {
            found.push(path);
        }
    }
    found.sort_unstable();
    Ok(found)
}
fn prune(dir: &Path, keep: usize) -> ComfortResult<()> {
    let all = all(dir)?;
    for old in &all[..all.len().saturating_sub(keep)] {
        // Without its manifest nobody takes the rest for a backup.
        std::fs::remove_file(manifest_of(old)).map_err(io)?;
        std::fs::remove_file(old).map_err(io)?;
    }
    Ok(())
}

/// A backup of a server that is stopped.
pub(crate) async fn backup(root: &Path, dir: &Path) -> Result<PathBuf> {
    accounts::validate(root)?;
    Backups::new(root, dir.into(), MINUTE, 1)?;
    if !file(root).try_exists()? {
        return Err("there is no database to back up".into());
    }
    let backend = open(root).await?;
    let result = write(&backend, dir, now_ms()).await;
    if let Backend::Redb(store) = backend {
        store.shutdown().await?;
    }
    Ok(result?)
}

/// Checks a backup and describes it. With `root`, a directory that does not exist yet, a
/// server can start from it. Nobody is logged in there, because a browser that was logged out
/// after the backup would be logged in again.
pub(crate) async fn restore(from: &Path, root: Option<&Path>) -> Result<String> {
    let text = std::fs::read(manifest_of(from)).map_err(|_| "this backup has no manifest")?;
    let manifest: BackupManifest = serde_json::from_slice(&text)?;
    RedbStorage::restore(from.into(), manifest.clone(), None).await?;
    let report = inspect(from).await?;
    let Some(root) = root else {
        return Ok(report);
    };
    accounts::initialize(root)?;
    // Until everything is there no server starts from it.
    set_mark(root, &format!("{FORMAT} moving"))?;
    make_directory(root)?;
    RedbStorage::restore(from.into(), manifest, Some(file(root))).await?;
    let store = RedbStorage::open_existing(config(file(root))).await?;
    let forgotten = Repository::new(&store).forget_logins().await;
    store.shutdown().await?;
    forgotten?;
    if inspect(&file(root)).await? != report {
        return Err("the restored database differs from the backup".into());
    }
    set_mark(root, &FORMAT.to_string())?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{order, who, Dir};
    use super::*;

    fn private(name: &str, dir: &Dir) -> PathBuf {
        use std::os::unix::fs::DirBuilderExt;
        let path = dir.0.join(name);
        let made = std::fs::DirBuilder::new().mode(0o700).create(&path);
        made.unwrap();
        path
    }

    #[tokio::test]
    async fn a_backup_of_a_running_server_becomes_a_server() -> Result<()> {
        let (dir, away) = (Dir::new(), Dir::new());
        let to = private("backups", &away);
        let ledger = dir.open().await;
        ledger.purchase(who(1), order(1, 3, 2, 10)).await?;
        let repo = Repository::new(ledger.kv());
        repo.save_logins("somebody").await?;
        let mut backups = Backups::new(&dir.0, to.clone(), MINUTE, 2)?;
        let one = async |backups: &mut Backups, now| {
            backups.step(&ledger, now, false).await;
            backups.step(&ledger, now, true).await;
        };
        one(&mut backups, 1_000).await;
        let report = audit(&ledger).await?;
        // What happens later is not in it.
        ledger.purchase(who(1), order(2, 1, 1, 10)).await?;
        let [first] = &all(&to)?[..] else {
            panic!("one backup")
        };
        assert_eq!(restore(first, None).await?, report);
        let new = away.0.canonicalize()?.join("restored");
        restore(first, Some(&new)).await?;
        assert!(
            restore(first, Some(&new)).await.is_err(),
            "never over anything"
        );
        let again = Ledger::open(&new, Options::default()).await?;
        assert_eq!(again.bag(who(1)).await?.1, 90);
        assert_eq!(Repository::new(again.kv()).load_logins().await?, None);
        again.shut().await?;
        assert_eq!(ledger.bag(who(1)).await?.1, 80, "the original goes on");
        // Only so many are kept, and other files are none of our business.
        std::fs::write(to.join("kelp-notes.redb"), "mine")?;
        for now in [70_000, 140_000] {
            one(&mut backups, now).await;
        }
        let names = all(&to)?;
        assert_eq!(names.len(), 2);
        assert!(!first.exists() && to.join("kelp-notes.redb").exists());
        // A byte that changed, a missing end and a missing manifest are all refused.
        let good = std::fs::read(&names[0])?;
        let mut bad = good.clone();
        bad[good.len() / 2] ^= 1;
        for content in [&bad[..], &good[..good.len() - 1]] {
            std::fs::write(&names[0], content)?;
            assert!(restore(&names[0], None).await.is_err());
        }
        std::fs::write(&names[0], &good)?;
        restore(&names[0], None).await?;
        std::fs::remove_file(manifest_of(&names[0]))?;
        assert!(restore(&names[0], None).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn a_backup_that_fails_leaves_nothing_and_stops_nobody() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let (dir, away) = (Dir::new(), Dir::new());
        let ledger = dir.open().await;
        let to = private("backups", &away);
        assert!(
            Backups::new(&dir.0, dir.0.clone(), MINUTE, 1).is_err(),
            "inside"
        );
        let mut backups = Backups::new(&dir.0, to.clone(), MINUTE, 1)?;
        let mode = |m| std::fs::set_permissions(&to, std::fs::Permissions::from_mode(m));
        mode(0o500)?;
        backups.step(&ledger, 1_000, false).await;
        backups.step(&ledger, 1_000, true).await;
        assert_eq!(std::fs::read_dir(&to)?.count(), 0);
        ledger.purchase(who(1), order(1, 1, 0, 1)).await?;
        mode(0o700)?;
        backups.step(&ledger, 90_000, false).await;
        backups.step(&ledger, 90_000, true).await;
        assert_eq!(all(&to)?.len(), 1);
        mode(0o755)?;
        assert!(
            Backups::new(&dir.0, to.clone(), MINUTE, 1).is_err(),
            "readable"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_full_disk_refuses_changes_and_keeps_all_that_it_confirmed() -> Result<()> {
        let dir = Dir::new();
        dir.open().await.shut().await?;
        let path = file(&dir.0);
        let small = comfort::storage::RedbConfig {
            max_bytes: std::fs::metadata(&path)?.len() + 64 * 1024,
            ..config(path)
        };
        let store = RedbStorage::open_existing(small).await?;
        let ledger = Ledger::start(Backend::Redb(store), Options::default()).await?;
        let mut stored = 0;
        let full = loop {
            match ledger.purchase(who(stored + 1), order(1, 1, 0, 1)).await {
                Ok(_) => stored += 1,
                Err(error) => break error,
            }
            assert!(stored < 20_000, "never full");
        };
        assert!(stored > 0, "{full:?}");
        // From here on nothing is accepted that could be lost.
        for page in 0..3 {
            let more = order(2 + page, 1, 0, 1);
            assert!(ledger.purchase(who(1), more).await.is_err());
        }
        assert!(
            ledger.shut().await.is_err(),
            "says that it could not finish"
        );
        // With room again everything that was confirmed is there, and nothing else.
        let ledger = dir.open().await;
        for n in 1..=stored + 1 {
            let (bag, credits, ..) = ledger.bag(who(n)).await?;
            let dirt = bag.contains(&(2, 1));
            let expected = if n <= stored {
                (true, 99)
            } else {
                (false, 100)
            };
            assert_eq!((dirt, credits), expected, "account {n} of {stored}");
        }
        audit(&ledger).await?;
        let next = order(2, 0, 1, 1);
        ledger
            .purchase(who(1), next)
            .await
            .map(drop)
            .map_err(Into::into)
    }
}
