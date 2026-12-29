//! Versioned documents. Every persisted JSON value uses this envelope.
use super::{ComfortError, ComfortResult};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;

/// Upgrades a payload by exactly one version.
pub type Migration = fn(Value) -> ComfortResult<Value>;

/// Document kind with one migration per historical version. The current version
/// is therefore `migrations.len() + 1` and gaps are impossible.
#[derive(Clone, Copy, Debug)]
pub struct Schema {
    pub kind: &'static str,
    pub migrations: &'static [Migration],
    pub max_bytes: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    kind: String,
    version: u32,
    data: T,
}

impl Schema {
    pub const fn version(&self) -> u32 {
        self.migrations.len() as u32 + 1
    }
    pub fn encode<T: Serialize>(&self, data: &T) -> ComfortResult<Vec<u8>> {
        let bytes = serde_json::to_vec(&Envelope {
            kind: self.kind.into(),
            version: self.version(),
            data,
        })
        .map_err(|e| ComfortError::storage(format!("encode {}: {e}", self.kind)))?;
        if bytes.len() > self.max_bytes {
            return Err(ComfortError::limit_exceeded(format!(
                "{} document too large",
                self.kind
            )));
        }
        Ok(bytes)
    }
    pub fn decode<T: DeserializeOwned>(&self, bytes: &[u8]) -> ComfortResult<T> {
        let invalid = |e: &dyn std::fmt::Display| {
            ComfortError::validation(format!("invalid {} document: {e}", self.kind))
        };
        if bytes.len() > self.max_bytes {
            return Err(ComfortError::limit_exceeded(format!(
                "{} document too large",
                self.kind
            )));
        }
        let doc: Envelope<Value> = serde_json::from_slice(bytes).map_err(|e| invalid(&e))?;
        if doc.kind != self.kind || doc.version == 0 || doc.version > self.version() {
            return Err(invalid(&format!(
                "kind {} version {}",
                doc.kind, doc.version
            )));
        }
        let mut data = doc.data;
        for step in &self.migrations[doc.version as usize - 1..] {
            data = step(data)?;
        }
        serde_json::from_value(data).map_err(|e| invalid(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Schema = Schema {
        kind: "demo",
        migrations: &[|mut v| {
            v["new"] = 7.into();
            Ok(v)
        }],
        max_bytes: 200,
    };
    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Demo {
        old: u8,
        new: u8,
    }
    #[test]
    fn upgrades_and_rejects() {
        let old = br#"{"kind":"demo","version":1,"data":{"old":1}}"#;
        assert_eq!(S.decode::<Demo>(old).unwrap(), Demo { old: 1, new: 7 });
        let d = Demo { old: 2, new: 3 };
        assert_eq!(S.decode::<Demo>(&S.encode(&d).unwrap()).unwrap(), d);
        for bad in [
            &br#"{"kind":"demo","version":3,"data":{}}"#[..],
            br#"{"kind":"demo","version":0,"data":{}}"#,
            br#"{"kind":"other","version":2,"data":{"old":1,"new":1}}"#,
            br#"{"kind":"demo","version":2,"data":{"old":300,"new":1}}"#,
            b"[]",
        ] {
            assert!(S.decode::<Demo>(bad).is_err());
        }
        assert!(S.encode(&"x".repeat(300)).is_err());
    }
}
