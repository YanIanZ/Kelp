//! Fresh Unix QA accounts. Use a trusted, stable parent directory owned by
//! the operator. Do not allow concurrent changes to directory components.
//! Run blocking storage and Argon2id operations on the authentication worker.
use comfort::prelude::*;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

const MARKER: &str = ".kelp-accounts";
const VERSION: &[u8] = b"kelp-local-accounts-v1\n";

fn failed() -> ComfortError {
    ComfortError::config("unavailable or invalid private Kelp account store")
}

fn io_error(_: io::Error) -> ComfortError {
    failed()
}

fn check_path(path: &Path) -> ComfortResult<()> {
    if path.file_name().is_none() || path.components().any(|c| c == Component::ParentDir) {
        return Err(failed());
    }
    for p in path
        .ancestors()
        .skip(1)
        .filter(|p| !p.as_os_str().is_empty())
    {
        if !fs::symlink_metadata(p).map_err(io_error)?.is_dir() {
            return Err(failed());
        }
    }
    Ok(())
}

fn create(path: &Path, bytes: &[u8]) -> ComfortResult<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(io_error)?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        // Only remove the entry after this call has exclusively created it.
        let _ = fs::remove_file(path);
        return Err(io_error(error));
    }
    Ok(())
}

fn sync(root: &Path) -> ComfortResult<()> {
    File::open(root)
        .and_then(|dir| dir.sync_all())
        .map_err(io_error)
}

/// Refuses every existing directory, including empty ones.
pub fn initialize(root: &Path) -> ComfortResult<()> {
    check_path(root)?;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(root)
        .map_err(io_error)?;
    create(&root.join(MARKER), VERSION)?;
    sync(root)?;
    // The marker and the parent directory entry must both survive a crash.
    let parent = root
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    sync(parent)?;
    validate(root)
}

fn private_file(path: &Path, links: u64) -> ComfortResult<fs::Metadata> {
    let meta = fs::symlink_metadata(path).map_err(io_error)?;
    if !meta.is_file() || meta.mode() & 0o7777 != 0o600 || meta.nlink() != links || meta.len() > 600
    {
        return Err(failed());
    }
    Ok(meta)
}

/// Check the physical directory and exact store format before binding.
pub fn validate(root: &Path) -> ComfortResult<()> {
    check_path(root)?;
    // A trailing slash forces lstat to follow the final symlink on Unix.
    let physical: PathBuf = root.components().collect();
    let dir = fs::symlink_metadata(physical).map_err(io_error)?;
    if !dir.is_dir() || dir.mode() & 0o7777 != 0o700 {
        return Err(failed());
    }
    let marker = root.join(MARKER);
    if private_file(&marker, 1)?.uid() != dir.uid()
        || fs::read(marker).map_err(io_error)? != VERSION
    {
        return Err(failed());
    }
    Ok(())
}

pub(crate) fn key(name: &str) -> ComfortResult<String> {
    if !(3..=20).contains(&name.len()) || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(ComfortError::validation(
            "expected 3-20 ASCII letters or digits",
        ));
    }
    Ok(name.to_ascii_lowercase())
}

pub(crate) fn random_id() -> ComfortResult<AccountId> {
    let mut bytes = [0; 8];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(io_error)?;
    AccountId::new(u64::from_ne_bytes(bytes)).ok_or_else(failed)
}

fn by_id(root: &Path, id: AccountId) -> PathBuf {
    root.join(format!("id-{}", id.get()))
}

/// Reserve a unique ID, then publish its fully written record by name using
/// an exclusive hard link. Interrupted unpublished IDs are never reused.
pub fn register(root: &Path, name: &str, password: &SecretValue) -> ComfortResult<AccountId> {
    let index_name = key(name)?;
    validate(root)?;
    if !(12..=128).contains(&password.expose_bytes().len()) {
        return Err(ComfortError::validation("expected 12-128 password bytes"));
    }
    let phc = PasswordVault::default().hash_password(password)?;
    let id = random_id()?;
    let record = by_id(root, id);
    create(&record, format!("{}:{name}:{phc}", id.get()).as_bytes())?;
    sync(root)?;
    if let Err(e) = fs::hard_link(&record, root.join(format!("user-{index_name}"))) {
        if e.kind() == io::ErrorKind::AlreadyExists {
            fs::remove_file(record).map_err(io_error)?;
            sync(root)?;
            return Err(ComfortError::conflict("name unavailable"));
        }
        return Err(failed());
    }
    sync(root)?;
    Ok(id)
}

pub(crate) fn account_name(root: &Path, id: AccountId) -> ComfortResult<String> {
    let path = by_id(root, id);
    private_file(&path, 2)?;
    let raw = fs::read_to_string(path).map_err(io_error)?;
    let mut fields = raw.split(':');
    if fields.next().and_then(|value| value.parse::<u64>().ok()) != Some(id.get()) {
        return Err(failed());
    }
    let name = fields.next().ok_or_else(failed)?;
    let (indexed, _) = lookup(root, name)?;
    if indexed != id {
        return Err(failed());
    }
    Ok(name.to_owned())
}

/// Returns a sensitive PHC string for in-process verification only.
pub fn lookup(root: &Path, name: &str) -> ComfortResult<(AccountId, String)> {
    lookup_record(root, name).map(|(id, phc, _)| (id, phc))
}

pub(crate) fn lookup_record(root: &Path, name: &str) -> ComfortResult<(AccountId, String, String)> {
    let name = key(name)?;
    validate(root)?;
    let path = root.join(format!("user-{name}"));
    let meta = private_file(&path, 2)?;
    let raw = fs::read_to_string(path).map_err(io_error)?;
    let mut fields = raw.split(':');
    let id = fields
        .next()
        .and_then(|v| v.parse().ok())
        .and_then(AccountId::new)
        .ok_or_else(failed)?;
    let stored = fields.next().ok_or_else(failed)?;
    let phc = fields.next().ok_or_else(failed)?;
    let index = private_file(&by_id(root, id), 2)?;
    if key(stored)? != name
        || fields.next().is_some()
        || !phc.starts_with("$argon2id$")
        || (index.dev(), index.ino()) != (meta.dev(), meta.ino())
        || meta.uid() != fs::symlink_metadata(root).map_err(io_error)?.uid()
    {
        return Err(failed());
    }
    Ok((id, phc.to_owned(), stored.to_owned()))
}

pub(crate) fn read_checkpoint(
    root: &Path,
    id: AccountId,
) -> ComfortResult<Option<(String, u32, u32)>> {
    let path = root.join(format!("checkpoint-{}", id.get()));
    if !path.try_exists().map_err(io_error)? {
        return Ok(None);
    }
    private_file(&path, 1)?;
    let text = fs::read_to_string(path).map_err(io_error)?;
    let mut fields = text.split(':');
    let world = fields.next().ok_or_else(failed)?.to_owned();
    let x = fields
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(failed)?;
    let y = fields
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(failed)?;
    if fields.next().is_some() {
        return Err(failed());
    }
    Ok(Some((world, x, y)))
}

pub(crate) fn write_checkpoint(root: &Path, id: AccountId, body: &str) -> ComfortResult<()> {
    replace_private(root, id, "checkpoint", body.as_bytes())
}

pub(crate) fn read_bag(root: &Path, id: AccountId) -> ComfortResult<Option<Vec<u8>>> {
    read_private(root, id, "bag")
}
pub(crate) fn read_private(
    root: &Path,
    id: AccountId,
    key: &str,
) -> ComfortResult<Option<Vec<u8>>> {
    let path = root.join(format!("{key}-{}", id.get()));
    if !path.try_exists().map_err(io_error)? {
        return Ok(None);
    }
    private_file(&path, 1)?;
    fs::read(path).map(Some).map_err(io_error)
}

pub(crate) fn replace_private(
    root: &Path,
    id: AccountId,
    key: &str,
    body: &[u8],
) -> ComfortResult<()> {
    let tmp = root.join(format!(".{key}-{}", random_id()?.get()));
    create(&tmp, body)?;
    if let Err(e) = fs::rename(&tmp, root.join(format!("{key}-{}", id.get()))) {
        let _ = fs::remove_file(tmp);
        return Err(io_error(e));
    }
    sync(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn fresh() -> PathBuf {
        std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kelp-{}", random_id().unwrap().get()))
    }

    #[test]
    fn isolated_store() -> ComfortResult<()> {
        let root = fresh();
        initialize(&root)?;
        assert!(initialize(&root).is_err());
        assert!(register(&root, "Test01", &SecretValue::new(b"short".to_vec())).is_err());
        let pass = SecretValue::new(b"qa-password-long".to_vec());
        for bad in ["..", "../abc", "a/b", "Ábc", "abc ", "ab"] {
            assert!(register(&root, bad, &pass).is_err());
        }
        let id = register(&root, "Test01", &pass)?;
        assert_eq!(account_name(&root, id)?, "Test01");
        assert!(register(&root, "test01", &pass).is_err());
        let (saved, phc) = lookup(&root, "TEST01")?;
        assert_eq!(saved, id);
        PasswordVault::default().verify_password(&pass, &phc)?;
        let record = root.join("user-test01");
        fs::set_permissions(&record, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(lookup(&root, "test01").is_err());
        fs::remove_file(&record).unwrap();
        symlink(by_id(&root, id), record).unwrap();
        assert!(lookup(&root, "test01").is_err());
        fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn reject_foreign_or_exposed_roots() {
        let root = fresh();
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        assert!(validate(&root).is_err());
        assert!(initialize(&root).is_err());
        fs::remove_dir(&root).unwrap();
        initialize(&root).unwrap();
        let alias = fresh();
        symlink(&root, &alias).unwrap();
        assert!(validate(&alias).is_err());
        assert!(validate(&alias.join("")).is_err());
        assert!(initialize(&alias.join("child")).is_err());
        fs::remove_file(alias).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(validate(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn concurrent_registration_publishes_one_record() -> ComfortResult<()> {
        let root = fresh();
        initialize(&root)?;
        let password = SecretValue::new(b"qa-password-long".to_vec());
        let results = std::thread::scope(|scope| {
            let first = scope.spawn(|| register(&root, "Test01", &password));
            let second = scope.spawn(|| register(&root, "test01", &password));
            [first.join().unwrap(), second.join().unwrap()]
        });
        let registered: Vec<_> = results.into_iter().filter_map(Result::ok).collect();
        assert_eq!(registered.len(), 1);
        assert_eq!(lookup(&root, "TEST01")?.0, registered[0]);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 3);
        fs::remove_dir_all(root).unwrap();
        Ok(())
    }
}
