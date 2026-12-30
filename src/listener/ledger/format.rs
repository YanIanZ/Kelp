//! Protects the ledger file from builds that cannot go back.
//!
//! `ledger.format` names the format of `ledger.wal`. Opening an older file with this
//! build changes it for good, so a copy is made first. A file of a newer format is
//! refused before anything reads it.
use super::super::Result;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

/// 1: Comfort before 1.6, or a journal without entries of several receipts.
/// 2: bags with four slots and four items.
pub(super) const FORMAT: u32 = 3;

fn sync(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

/// The first name of its kind that is not taken. Copies are never overwritten.
fn keep(root: &Path, log: &Path, format: u32) -> Result<String> {
    for n in 1..100 {
        let name = match n {
            1 => format!("ledger-format{format}.wal"),
            n => format!("ledger-format{format}-{n}.wal"),
        };
        let copy = root.join(&name);
        if copy.try_exists()? {
            continue;
        }
        let partial = root.join("ledger-copy.partial");
        let bytes = std::fs::copy(log, &partial)?;
        let file = OpenOptions::new().write(true).open(&partial)?;
        file.sync_all()?;
        if bytes != log.metadata()?.len() {
            return Err("ledger changed while it was copied".into());
        }
        std::fs::rename(&partial, &copy)?;
        sync(root)?;
        return Ok(name);
    }
    Err("too many copies of old ledgers, move them elsewhere".into())
}

pub(super) fn prepare(root: &Path) -> Result<()> {
    let (log, mark) = (root.join("ledger.wal"), root.join("ledger.format"));
    let found: Option<u32> = match std::fs::read_to_string(&mark) {
        Ok(text) => Some(text.trim().parse().map_err(|_| "invalid ledger.format")?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    match found {
        Some(FORMAT) => return Ok(()),
        Some(newer) if newer > FORMAT => {
            return Err(format!("ledger has format {newer}, this build knows {FORMAT}").into())
        }
        _ => {}
    }
    if log.metadata().is_ok_and(|m| m.len() > 0) {
        let name = keep(root, &log, found.unwrap_or(1))?;
        eprintln!("qa ledger is brought to format {FORMAT}, the old one is kept as {name}");
    } else {
        let old = |e: std::io::Result<std::fs::DirEntry>| {
            e.is_ok_and(|e| e.file_name().to_string_lossy().starts_with("bag"))
        };
        if std::fs::read_dir(root)?.any(old) {
            eprintln!("qa bags of earlier builds are kept but not used, everyone starts anew");
        }
    }
    let partial = root.join("ledger.format.partial");
    let mut file = File::create(&partial)?;
    writeln!(file, "{FORMAT}")?;
    file.sync_all()?;
    std::fs::rename(partial, mark)?;
    sync(root)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::Dir;
    use super::*;

    #[test]
    fn old_ledgers_are_copied_once_and_newer_ones_refused() -> Result<()> {
        let dir = Dir::new();
        let (log, mark) = (dir.0.join("ledger.wal"), dir.0.join("ledger.format"));
        let copies = || {
            let files = std::fs::read_dir(&dir.0).unwrap();
            let name = |e: std::io::Result<std::fs::DirEntry>| e.unwrap().file_name();
            let is_copy = |n: &std::ffi::OsString| n.to_string_lossy().contains("-format");
            files.map(name).filter(is_copy).count()
        };
        // Nothing there yet.
        prepare(&dir.0)?;
        assert_eq!(
            (std::fs::read_to_string(&mark)?.as_str(), copies()),
            ("3\n", 0)
        );
        // From an earlier build, then the same again after somebody went back.
        for (n, content) in ["first", "second"].into_iter().enumerate() {
            std::fs::write(&log, content)?;
            std::fs::remove_file(&mark)?;
            prepare(&dir.0)?;
            prepare(&dir.0)?;
            assert_eq!(copies(), n + 1);
            assert_eq!(std::fs::read_to_string(&log)?, content);
        }
        let read = |name: &str| std::fs::read_to_string(dir.0.join(name)).unwrap();
        assert_eq!(read("ledger-format1.wal"), "first");
        assert_eq!(read("ledger-format1-2.wal"), "second");
        for bad in ["4", "x"] {
            std::fs::write(&mark, bad)?;
            assert!(prepare(&dir.0).is_err());
        }
        assert_eq!((read("ledger.wal").as_str(), copies()), ("second", 2));
        Ok(())
    }
}
