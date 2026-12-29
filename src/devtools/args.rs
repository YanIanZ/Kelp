use crate::base::{ComfortError, ComfortResult};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Largest file any tool reads.
const MAX_FILE: u64 = 32 * 1024 * 1024;

/// `--name value` options and `--name` switches.
pub(super) struct Args {
    values: BTreeMap<String, Option<String>>,
    known: String,
    used: RefCell<Vec<String>>,
}

impl Args {
    pub fn parse(raw: &[String], usage: &str) -> ComfortResult<Self> {
        let mut values = BTreeMap::new();
        let mut raw = raw.iter().peekable();
        while let Some(arg) = raw.next() {
            let name = arg
                .strip_prefix("--")
                .filter(|n| {
                    usage.contains(&format!("--{n}")) || usage.contains("generation options")
                })
                .ok_or_else(|| {
                    ComfortError::validation(format!("unexpected '{arg}'. Options: {usage}"))
                })?;
            let value = raw.next_if(|v| !v.starts_with("--")).cloned();
            if values.insert(name.to_owned(), value).is_some() {
                return Err(ComfortError::validation(format!("--{name} given twice")));
            }
        }
        Ok(Self {
            values,
            known: usage.into(),
            used: RefCell::default(),
        })
    }
    pub fn switch(&self, name: &str) -> bool {
        self.used.borrow_mut().push(name.into());
        self.values.contains_key(name)
    }
    pub fn text(&self, name: &str) -> ComfortResult<Option<&str>> {
        self.used.borrow_mut().push(name.into());
        match self.values.get(name) {
            None => Ok(None),
            Some(Some(v)) => Ok(Some(v)),
            Some(None) => Err(ComfortError::validation(format!("--{name} needs a value"))),
        }
    }
    pub fn required(&self, name: &str) -> ComfortResult<&str> {
        self.text(name)?.ok_or_else(|| {
            ComfortError::validation(format!("missing --{name}. Options: {}", self.known))
        })
    }
    pub fn number<T: FromStr>(&self, name: &str, default: T) -> ComfortResult<T> {
        match self.text(name)? {
            None => Ok(default),
            Some(v) => v
                .parse()
                .map_err(|_| ComfortError::validation(format!("--{name} is not a valid number"))),
        }
    }
    /// `100x60`.
    pub fn size(&self) -> ComfortResult<(u16, u16)> {
        let Some(v) = self.text("size")? else {
            return Ok((100, 60));
        };
        v.split_once('x')
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
            .ok_or_else(|| ComfortError::validation("--size must look like 100x60"))
    }
    /// Contents of the file given as `--NAME`.
    pub fn file(&self, name: &str) -> ComfortResult<Option<Vec<u8>>> {
        let Some(path) = self.text(name)? else {
            return Ok(None);
        };
        let failed = |e: std::io::Error| ComfortError::storage(format!("{path}: {e}"));
        if std::fs::metadata(path).map_err(failed)?.len() > MAX_FILE {
            return Err(ComfortError::limit_exceeded(format!("{path} is too large")));
        }
        std::fs::read(path).map(Some).map_err(failed)
    }
    /// Destination below `target/kelp-dev` unless `--out` names another.
    pub fn output(&self, default: &str) -> ComfortResult<PathBuf> {
        Ok(match self.text("out")? {
            Some(path) => path.into(),
            None => Path::new("target/kelp-dev").join(default),
        })
    }
    pub fn finish(&self) -> ComfortResult<()> {
        let used = self.used.borrow();
        match self.values.keys().find(|k| !used.contains(k)) {
            Some(name) => Err(ComfortError::validation(format!(
                "--{name} had no effect here"
            ))),
            None => Ok(()),
        }
    }
}

pub(super) fn write(path: &Path, bytes: &[u8]) -> ComfortResult<()> {
    let failed = |e: std::io::Error| ComfortError::storage(format!("{}: {e}", path.display()));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(failed)?;
    }
    std::fs::write(path, bytes).map_err(failed)?;
    println!("wrote {} ({} bytes)", path.display(), bytes.len());
    Ok(())
}
