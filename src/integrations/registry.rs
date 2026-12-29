//! Consumer side of Nemo's signed releases, contract version 1. See
//! `docs/engineering/NEMO_CONTRACT.md`.
//!
//! Kelp opens no HTTPS connection. An operator's tool copies a release from Nemo
//! into a local directory. Kelp checks every byte of that copy against a release
//! ID and public key it was given separately, so neither Nemo's delivery nor the
//! copy has to be trusted.
use crate::base::{ComfortError, ComfortResult, ItemId};
use crate::items::ItemCatalog;
use ring::{digest, signature};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Formats of the manifest and the catalog this build understands.
pub const SUPPORTED_FORMATS: [u16; 1] = [1];
const MIB: usize = 1024 * 1024;
const MAX_MANIFEST: usize = MIB;
const MAX_CATALOG: usize = 8 * MIB;
const MAX_ASSET: usize = 4 * MIB;
const MAX_RELEASE: usize = 16 * MIB;
const MAX_ITEMS: usize = 32_768;

/// Where content came from. Logged and shown, so that a test with the stand-in is
/// never mistaken for one with Nemo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentSource {
    /// [`MockNemo`](super::nemo::MockNemo) or fixtures.
    StandIn,
    /// A signed release with this ID.
    Release(String),
}

/// What an operator approved, delivered apart from the release itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleasePin {
    pub release: String,
    /// Ed25519 key as 64 lowercase hexadecimal digits.
    pub public_key: String,
}

/// Item as Nemo publishes it. Kelp decides what a behavior name means.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryItem {
    pub id: u16,
    pub key: String,
    pub version: u32,
    pub builtin: bool,
    pub category: String,
    pub rarity: u16,
    pub tradeable: bool,
    pub stack: u16,
    pub texture: Option<String>,
    pub sprite: Option<[u16; 2]>,
    pub behavior: Option<String>,
    pub properties: BTreeMap<String, String>,
    pub dependencies: BTreeSet<String>,
    pub deprecated: bool,
    pub successor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    format: u16,
    #[allow(dead_code)]
    reserved: Vec<[u16; 2]>,
    items: Vec<RegistryItem>,
}

#[derive(Deserialize)]
struct Format {
    format: u16,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[allow(dead_code)]
    format: u16,
    items: String,
    assets: BTreeMap<String, String>,
}

/// Verified release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    id: String,
    items: BTreeMap<u16, RegistryItem>,
    /// Asset name to its SHA-256.
    assets: BTreeMap<String, String>,
}

fn invalid(what: &str) -> ComfortError {
    ComfortError::validation(format!("Nemo release: {what}"))
}
fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn sha256(bytes: &[u8]) -> String {
    let hash = digest::digest(&digest::SHA256, bytes);
    hash.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}
/// Tells an incompatible release from a damaged one.
fn negotiate(json: &[u8], what: &str) -> ComfortResult<()> {
    let Format { format } =
        serde_json::from_slice(json).map_err(|_| invalid(&format!("unreadable {what}")))?;
    if SUPPORTED_FORMATS.contains(&format) {
        return Ok(());
    }
    Err(ComfortError::config(format!(
        "Nemo release: {what} has format {format}, supported are {SUPPORTED_FORMATS:?}"
    )))
}

impl ReleasePin {
    pub fn new(release: &str, public_key: &str) -> ComfortResult<Self> {
        if !is_hash(release) || !is_hash(public_key) {
            return Err(invalid("release ID and key need 64 hexadecimal digits"));
        }
        Ok(Self {
            release: release.into(),
            public_key: public_key.into(),
        })
    }
    fn authenticate(&self, manifest: &[u8], signature: &[u8]) -> ComfortResult<Manifest> {
        if sha256(manifest) != self.release {
            return Err(invalid("manifest is not the approved release"));
        }
        let key: Vec<u8> = (0..64)
            .step_by(2)
            .filter_map(|i| u8::from_str_radix(self.public_key.get(i..i + 2)?, 16).ok())
            .collect();
        signature::UnparsedPublicKey::new(&signature::ED25519, key)
            .verify(manifest, signature)
            .map_err(|_| ComfortError::unauthorized("Nemo release: wrong signature"))?;
        negotiate(manifest, "manifest")?;
        let m: Manifest =
            serde_json::from_slice(manifest).map_err(|_| invalid("unreadable manifest"))?;
        let safe = |name: &String| {
            (1..=80).contains(&name.len())
                && !name.starts_with('.')
                && name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-.".contains(&c))
        };
        if !is_hash(&m.items)
            || m.assets.len() > 1024
            || !m
                .assets
                .iter()
                .all(|(name, hash)| safe(name) && is_hash(hash))
        {
            return Err(invalid("manifest lists something unsafe"));
        }
        Ok(m)
    }
}

fn read(path: PathBuf, max: usize) -> ComfortResult<Vec<u8>> {
    let missing = |_| ComfortError::not_found("Nemo release: a file is missing from the copy");
    // A link could point outside the directory the operator prepared.
    if !path.symlink_metadata().map_err(missing)?.is_file() {
        return Err(invalid("copy contains something other than files"));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(missing)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(missing)?;
    if bytes.len() > max {
        return Err(ComfortError::limit_exceeded("Nemo release: file too large"));
    }
    Ok(bytes)
}

fn parse_catalog(bytes: &[u8]) -> ComfortResult<BTreeMap<u16, RegistryItem>> {
    // ASCII NEMO, u16 format, u32 length, JSON. Integers are little endian.
    let (head, json) = bytes
        .split_at_checked(10)
        .ok_or_else(|| invalid("truncated catalog"))?;
    if &head[..4] != b"NEMO"
        || u32::from_le_bytes([head[6], head[7], head[8], head[9]]) as usize != json.len()
    {
        return Err(invalid("not a Nemo catalog"));
    }
    negotiate(json, "catalog")?;
    let c: Catalog = serde_json::from_slice(json).map_err(|_| invalid("unreadable catalog"))?;
    if c.format != u16::from_le_bytes([head[4], head[5]])
        || c.items.is_empty()
        || c.items.len() > MAX_ITEMS
    {
        return Err(invalid("inconsistent catalog"));
    }
    let mut items = BTreeMap::new();
    let mut keys = BTreeSet::new();
    for item in c.items {
        if item.id == 0 || item.stack == 0 || !keys.insert(item.key.clone()) {
            return Err(invalid("catalog contains an unusable item"));
        }
        if items.insert(item.id, item).is_some() {
            return Err(invalid("two items share an ID"));
        }
    }
    Ok(items)
}

impl Release {
    /// Reads and verifies a complete local copy.
    pub fn load(root: &Path, pin: &ReleasePin) -> ComfortResult<Self> {
        let manifest = read(root.join(&pin.release), MAX_MANIFEST)?;
        let signature = read(root.join(format!("{}.sig", pin.release)), 64)?;
        let m = pin.authenticate(&manifest, &signature)?;
        let object = |hash: &str, max| {
            let bytes = read(root.join(hash), max)?;
            match sha256(&bytes) == hash {
                true => Ok(bytes),
                false => Err(invalid("a file does not match its digest")),
            }
        };
        let catalog = object(&m.items, MAX_CATALOG)?;
        let items = parse_catalog(&catalog)?;
        let mut total = catalog.len();
        for hash in m.assets.values() {
            total += object(hash, MAX_ASSET)?.len();
            if total > MAX_RELEASE {
                return Err(ComfortError::limit_exceeded("Nemo release: too large"));
            }
        }
        let used: BTreeSet<_> = items.values().filter_map(|i| i.texture.as_ref()).collect();
        if used != m.assets.keys().collect() {
            return Err(invalid("items and assets do not match"));
        }
        Ok(Self {
            id: pin.release.clone(),
            items,
            assets: m.assets,
        })
    }
    pub fn source(&self) -> ContentSource {
        ContentSource::Release(self.id.clone())
    }
    pub fn item(&self, id: u16) -> Option<&RegistryItem> {
        self.items.get(&id)
    }
    pub fn items(&self) -> impl Iterator<Item = &RegistryItem> {
        self.items.values()
    }
    pub fn asset(&self, name: &str) -> Option<&str> {
        self.assets.get(name).map(String::as_str)
    }

    /// Whether players' existing items keep their meaning. Every item the server
    /// uses must be a built-in one of the release with equal limits.
    pub fn check_compatible(&self, live: &ItemCatalog) -> ComfortResult<()> {
        for item in live.iter() {
            let id: u16 = crate::base::num::convert(item.id.get())?;
            let matches = self.item(id).is_some_and(|r| {
                r.builtin
                    && !r.deprecated
                    && r.key == item.slug.as_str()
                    && r.stack == item.max_stack
            });
            if !matches {
                return Err(ComfortError::conflict(format!(
                    "Nemo release: item {id} ({}) differs from the server",
                    item.slug
                )));
            }
        }
        Ok(())
    }
    /// Items the server does not implement. They must not reach players.
    pub fn unknown_to<'a>(
        &'a self,
        live: &'a ItemCatalog,
    ) -> impl Iterator<Item = &'a RegistryItem> {
        self.items()
            .filter(|i| ItemId::new(i.id.into()).is_none_or(|id| live.get(id).is_none()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;

    fn catalog(format: u16, extra: &str) -> Vec<u8> {
        let item = |id: u16, key: &str, stack: u16, more: &str| {
            format!(
                r#"{{"id":{id},"key":"{key}","version":1,"builtin":true,"category":"block","rarity":0,"tradeable":true,"stack":{stack},"texture":{more},"sprite":null,"behavior":null,"properties":{{}},"dependencies":[],"deprecated":false,"successor":null}}"#
            )
        };
        let json = format!(
            r#"{{"format":{format},"reserved":[],"items":[{},{}{extra}]}}"#,
            item(2, "dirt", 200, "null"),
            item(3, "leaf", 200, r#""leaf.txt""#)
        );
        let mut out = b"NEMO".to_vec();
        out.extend(format.to_le_bytes());
        out.extend((json.len() as u32).to_le_bytes());
        out.extend(json.as_bytes());
        out
    }
    struct Copy {
        dir: PathBuf,
        pin: ReleasePin,
    }
    impl Copy {
        fn new(format: u16, dat: &[u8]) -> Self {
            let n = crate::accounts::random_id().unwrap().get();
            let dir = std::env::temp_dir().join(format!("kelp-release-{n}"));
            std::fs::create_dir(&dir).unwrap();
            let random = ring::rand::SystemRandom::new();
            let secret = signature::Ed25519KeyPair::generate_pkcs8(&random).unwrap();
            let pair = signature::Ed25519KeyPair::from_pkcs8(secret.as_ref()).unwrap();
            let asset = b"synthetic";
            let manifest = format!(
                r#"{{"format":{format},"items":"{}","assets":{{"leaf.txt":"{}"}}}}"#,
                sha256(dat),
                sha256(asset)
            );
            let id = sha256(manifest.as_bytes());
            let put = |name: String, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();
            put(sha256(dat), dat);
            put(sha256(asset), asset);
            put(format!("{id}.sig"), pair.sign(manifest.as_bytes()).as_ref());
            put(id.clone(), manifest.as_bytes());
            let key: String = pair
                .public_key()
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            Self {
                dir,
                pin: ReleasePin::new(&id, &key).unwrap(),
            }
        }
        fn load(&self) -> ComfortResult<Release> {
            Release::load(&self.dir, &self.pin)
        }
    }
    impl Drop for Copy {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn verified_copies_load_and_any_change_is_noticed() {
        let copy = Copy::new(1, &catalog(1, ""));
        let release = copy.load().unwrap();
        assert_eq!(
            release.source(),
            ContentSource::Release(copy.pin.release.clone())
        );
        assert_eq!(release.item(2).unwrap().key, "dirt");
        assert_eq!(release.asset("leaf.txt").unwrap(), sha256(b"synthetic"));
        for entry in std::fs::read_dir(&copy.dir).unwrap() {
            let path = entry.unwrap().path();
            let good = std::fs::read(&path).unwrap();
            let mut bad = good.clone();
            bad[good.len() / 2] ^= 1;
            std::fs::write(&path, bad).unwrap();
            assert!(copy.load().is_err(), "{path:?} changed");
            std::fs::remove_file(&path).unwrap();
            assert!(copy.load().is_err(), "{path:?} missing");
            std::fs::write(&path, good).unwrap();
        }
        assert_eq!(copy.load().unwrap(), release);
        let mut other = copy.pin.clone();
        other.public_key = "0".repeat(64);
        assert!(Release::load(&copy.dir, &other).is_err());
        other = copy.pin.clone();
        other.release = "a".repeat(64);
        assert!(Release::load(&copy.dir, &other).is_err());
        assert!(ReleasePin::new("../state.json", &copy.pin.public_key).is_err());
    }

    #[test]
    fn unknown_formats_and_damaged_catalogs_are_told_apart() {
        let newer = Copy::new(2, &catalog(1, "")).load().unwrap_err();
        assert!(newer.message().contains("manifest has format 2"), "{newer}");
        let newer = Copy::new(1, &catalog(2, "")).load().unwrap_err();
        assert!(newer.message().contains("catalog has format 2"), "{newer}");
        let mut short = catalog(1, "");
        short.pop();
        assert!(Copy::new(1, &short).load().is_err());
        assert!(Copy::new(1, b"PK\x03\x04 legacy").load().is_err());
        let twice = catalog(1, "");
        let json = String::from_utf8(twice[10..].to_vec()).unwrap();
        let first = &json[json.find(r#"{"id":2"#).unwrap()..json.find(r#",{"id":3"#).unwrap()];
        assert!(Copy::new(1, &catalog(1, &format!(",{first}")))
            .load()
            .is_err());
    }

    #[test]
    fn items_in_use_must_keep_their_meaning() {
        use crate::items::ItemBuilder;
        let release = Copy::new(1, &catalog(1, "")).load().unwrap();
        let live = |id, slug, stack| {
            let item = ItemBuilder::new(id, slug, "Test").stack(stack).build();
            ItemCatalog::new([item.unwrap()]).unwrap()
        };
        let good = live(2, "dirt", 200);
        release.check_compatible(&good).unwrap();
        assert_eq!(release.unknown_to(&good).count(), 1);
        for bad in [
            live(2, "soil", 200),
            live(2, "dirt", 100),
            live(9, "dirt", 200),
        ] {
            assert!(release.check_compatible(&bad).is_err());
        }
    }
}
