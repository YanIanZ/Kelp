//! Accounts of earlier builds, one private file each. Only read, to move them.
//!
//! `id-ID` holds ID, name and password hash. `user-name` is a hard link to it, made once
//! the record was complete, so an ID without one was never an account.
use super::*;

/// What an earlier build kept of one account.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Old {
    pub id: AccountId,
    pub name: String,
    pub phc: String,
    pub point: Option<(String, u32, u32)>,
    pub style: Option<String>,
}

fn by_id(root: &Path, id: AccountId) -> PathBuf {
    root.join(format!("id-{}", id.get()))
}

/// Every account, in the order of their names. One that is damaged is an error.
pub(crate) fn read(root: &Path) -> ComfortResult<Vec<Old>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(root).map_err(io_error)? {
        let file = entry.map_err(io_error)?.file_name();
        if let Some(name) = file.to_str().and_then(|f| f.strip_prefix("user-")) {
            names.push(name.to_owned());
        }
    }
    names.sort_unstable();
    let old = |name: &String| {
        let (id, phc, name) = lookup(root, name)?;
        let style = read_private(root, id, "dialogs")?;
        Ok(Old {
            point: read_checkpoint(root, id)?,
            style: style
                .map(String::from_utf8)
                .transpose()
                .map_err(|_| failed())?,
            id,
            name,
            phc,
        })
    };
    let read = |name| {
        old(name).map_err(|_: ComfortError| ComfortError::config(format!("damaged account {name}")))
    };
    names.iter().map(read).collect()
}

/// The logins that browsers may use after a restart.
pub(crate) fn logins(root: &Path) -> ComfortResult<Option<String>> {
    let file = root.join("logins");
    let meta = match fs::symlink_metadata(&file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        meta => meta.map_err(io_error)?,
    };
    let owner = fs::symlink_metadata(root).map_err(io_error)?.uid();
    if !meta.is_file()
        || meta.mode() & 0o7777 != 0o600
        || meta.uid() != owner
        || meta.len() > 1 << 20
    {
        return Err(failed());
    }
    fs::read_to_string(file).map(Some).map_err(io_error)
}

fn lookup(root: &Path, name: &str) -> ComfortResult<(AccountId, String, String)> {
    let name = key(name)?;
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

fn read_checkpoint(root: &Path, id: AccountId) -> ComfortResult<Option<(String, u32, u32)>> {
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

fn read_private(root: &Path, id: AccountId, key: &str) -> ComfortResult<Option<Vec<u8>>> {
    let path = root.join(format!("{key}-{}", id.get()));
    if !path.try_exists().map_err(io_error)? {
        return Ok(None);
    }
    private_file(&path, 1)?;
    fs::read(path).map(Some).map_err(io_error)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::tests::fresh;
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    /// Writes an account the way earlier builds did.
    pub(crate) fn write(root: &Path, old: &Old) {
        let record = by_id(root, old.id);
        let text = format!("{}:{}:{}", old.id.get(), old.name, old.phc);
        create(&record, text.as_bytes()).unwrap();
        let name = old.name.to_lowercase();
        fs::hard_link(record, root.join(format!("user-{name}"))).unwrap();
        let file = |kind: &str| root.join(format!("{kind}-{}", old.id.get()));
        if let Some((world, x, y)) = &old.point {
            create(&file("checkpoint"), format!("{world}:{x}:{y}").as_bytes()).unwrap();
        }
        if let Some(style) = &old.style {
            create(&file("dialogs"), style.as_bytes()).unwrap();
        }
    }
    /// Makes a directory one of an earlier build.
    pub(crate) fn mark(root: &Path) {
        let _ = fs::remove_file(root.join(MARKER));
        create(&root.join(MARKER), FILES).unwrap();
    }
    pub(crate) fn old(id: u64, name: &str) -> Old {
        Old {
            id: AccountId::new(id).unwrap(),
            name: name.into(),
            phc: format!("$argon2id$synthetic{id}"),
            point: None,
            style: None,
        }
    }

    #[test]
    fn only_complete_private_accounts_are_read() {
        let root = fresh();
        initialize(&root).unwrap();
        mark(&root);
        assert_eq!(place(&root).unwrap(), Place::Files);
        let refused = validate(&root).unwrap_err().to_string();
        assert!(refused.contains("ledger-migrate"), "{refused}");
        let mut first = old(7, "Test01");
        first.point = Some(("HARBOR".into(), 3, 9));
        first.style = Some("a|b".into());
        write(&root, &first);
        write(&root, &old(u64::MAX, "Another"));
        // Reserved, but never published.
        create(&root.join("id-9"), b"9:Lost:$argon2id$x").unwrap();
        let all = read(&root).unwrap();
        assert!(all == [old(u64::MAX, "Another"), first]);

        let record = root.join("user-test01");
        fs::set_permissions(&record, fs::Permissions::from_mode(0o644)).unwrap();
        let error = read(&root).err().unwrap().to_string();
        assert!(error.contains("test01") && !error.contains("argon2"));
        fs::remove_file(&record).unwrap();
        symlink(root.join("id-7"), record).unwrap();
        assert!(read(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
