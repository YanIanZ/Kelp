use crate::base::{schema::Schema, ComfortError, ComfortResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const SCHEMA: Schema = Schema {
    kind: "kelp-assets",
    migrations: &[],
    max_bytes: 8 * 1024 * 1024,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Image,
    Sound,
    Music,
    Particle,
    Animation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub kind: AssetKind,
    /// Path below the content root.
    pub path: String,
    pub bytes: u64,
    /// Lowercase hexadecimal digest, verified by whoever downloads the file.
    pub sha256: String,
    /// Origin and license, required for every asset.
    pub license: String,
}

/// Index of authorized assets. Kelp refers to assets by key and never reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetManifest {
    pub content_version: u64,
    assets: BTreeMap<String, Asset>,
}

impl AssetManifest {
    pub fn from_json(bytes: &[u8]) -> ComfortResult<Self> {
        let manifest: Self = SCHEMA.decode(bytes)?;
        for (key, a) in &manifest.assets {
            let safe_path = !a.path.is_empty()
                && a.path.split('/').all(|part| {
                    !part.is_empty()
                        && part != "."
                        && part != ".."
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                });
            let digest = a.sha256.len() == 64
                && a.sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
            if !safe_path || !digest || a.license.trim().is_empty() {
                return Err(ComfortError::validation(format!(
                    "asset '{key}' has an invalid path, digest or license"
                )));
            }
        }
        Ok(manifest)
    }
    pub fn to_json(&self) -> ComfortResult<Vec<u8>> {
        SCHEMA.encode(self)
    }
    pub fn get(&self, key: &str) -> Option<&Asset> {
        self.assets.get(key)
    }
    pub fn require(&self, key: &str, kind: AssetKind) -> ComfortResult<&Asset> {
        self.get(key)
            .filter(|a| a.kind == kind)
            .ok_or_else(|| ComfortError::not_found(format!("{kind:?} asset '{key}'")))
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.assets.keys()
    }
}
