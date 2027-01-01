//! The private directory of a server, and what names of accounts look like. Use a trusted,
//! stable parent directory owned by the operator. Do not allow concurrent changes to
//! directory components.
//!
//! Accounts themselves are records of the database, see [`crate::storage`]. Earlier builds
//! kept them in [`files`] of this directory.
use comfort::prelude::*;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

pub(crate) mod files;

const MARKER: &str = ".kelp-accounts";
/// Accounts are files, which only earlier builds use.
const FILES: &[u8] = b"kelp-local-accounts-v1\n";
/// Accounts are in the database. Earlier builds refuse this.
const DATABASE: &[u8] = b"kelp-local-accounts-v2\n";

/// Where the accounts of a directory are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Files,
    Database,
}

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
    create(&root.join(MARKER), DATABASE)?;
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

/// Checks the physical directory and tells where its accounts are.
pub fn place(root: &Path) -> ComfortResult<Place> {
    check_path(root)?;
    // A trailing slash forces lstat to follow the final symlink on Unix.
    let physical: PathBuf = root.components().collect();
    let dir = fs::symlink_metadata(physical).map_err(io_error)?;
    if !dir.is_dir() || dir.mode() & 0o7777 != 0o700 {
        return Err(failed());
    }
    let marker = root.join(MARKER);
    if private_file(&marker, 1)?.uid() != dir.uid() {
        return Err(failed());
    }
    match fs::read(marker).map_err(io_error)?.as_slice() {
        FILES => Ok(Place::Files),
        DATABASE => Ok(Place::Database),
        _ => Err(failed()),
    }
}

/// Refuses every directory this build cannot use, before anything is bound.
pub fn validate(root: &Path) -> ComfortResult<()> {
    match place(root)? {
        Place::Database => Ok(()),
        Place::Files => Err(ComfortError::config(
            "accounts are from an earlier build, run 'dev ledger-migrate --root DIR'",
        )),
    }
}

/// From now on the accounts of this directory are those in the database.
pub(crate) fn moved(root: &Path) -> ComfortResult<()> {
    let next = root.join(format!("{MARKER}-{}", random_id()?.get()));
    create(&next, DATABASE)?;
    if let Err(e) = fs::rename(&next, root.join(MARKER)) {
        let _ = fs::remove_file(next);
        return Err(io_error(e));
    }
    sync(root)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    pub(super) fn fresh() -> PathBuf {
        std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kelp-{}", random_id().unwrap().get()))
    }

    #[test]
    fn names_have_one_spelling() {
        assert_eq!(key("Test01").unwrap(), "test01");
        for bad in ["..", "../abc", "a/b", "Ábc", "abc ", "ab"] {
            assert!(key(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reject_foreign_or_exposed_roots() {
        let root = fresh();
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        assert!(validate(&root).is_err());
        assert!(initialize(&root).is_err());
        fs::remove_dir(&root).unwrap();
        initialize(&root).unwrap();
        assert!(initialize(&root).is_err());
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
}
