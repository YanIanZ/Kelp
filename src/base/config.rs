//! Validated toolkit limits and feature flags.
use super::{schema::Schema, ComfortError, ComfortResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const SCHEMA: Schema = Schema {
    kind: "kelp-config",
    migrations: &[],
    max_bytes: 64 * 1024,
};

/// Optional behaviour. Unknown names fail to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    /// Record gameplay violations without rejecting the action.
    ObserveOnlySecurity,
    /// Emit development-only dialog previews.
    DialogPreview,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KelpConfig {
    pub tick_hz: u32,
    pub dialog_ttl_ms: u64,
    pub max_world_area: u32,
    pub max_edit_tiles: u32,
    pub interaction_range_tiles: u8,
    pub features: BTreeSet<Feature>,
}

impl Default for KelpConfig {
    fn default() -> Self {
        Self {
            tick_hz: 20,
            dialog_ttl_ms: 120_000,
            max_world_area: 200_000,
            max_edit_tiles: 20_000,
            interaction_range_tiles: 5,
            features: BTreeSet::new(),
        }
    }
}

impl KelpConfig {
    pub fn from_json(bytes: &[u8]) -> ComfortResult<Self> {
        let config: Self = SCHEMA.decode(bytes)?;
        config.validate()?;
        Ok(config)
    }
    pub fn to_json(&self) -> ComfortResult<Vec<u8>> {
        SCHEMA.encode(self)
    }
    pub fn validate(&self) -> ComfortResult<()> {
        let checks = [
            ("tick_hz", (1..=240).contains(&self.tick_hz)),
            (
                "dialog_ttl_ms",
                (1_000..=3_600_000).contains(&self.dialog_ttl_ms),
            ),
            (
                "max_world_area",
                (1..=1_000_000).contains(&self.max_world_area),
            ),
            (
                "max_edit_tiles",
                (1..=self.max_world_area).contains(&self.max_edit_tiles),
            ),
            (
                "interaction_range_tiles",
                (1..=32).contains(&self.interaction_range_tiles),
            ),
        ];
        match checks.iter().find(|(_, ok)| !ok) {
            Some((name, _)) => Err(ComfortError::config(format!("{name} is out of range"))),
            None => Ok(()),
        }
    }
    pub fn enabled(&self, feature: Feature) -> bool {
        self.features.contains(&feature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unknown_and_out_of_range() {
        let c = KelpConfig::default();
        assert_eq!(KelpConfig::from_json(&c.to_json().unwrap()).unwrap(), c);
        for data in [
            r#"{"tick_hz":0}"#,
            r#"{"typo":1}"#,
            r#"{"features":["nope"]}"#,
        ] {
            let doc = format!(r#"{{"kind":"kelp-config","version":1,"data":{data}}}"#);
            assert!(KelpConfig::from_json(doc.as_bytes()).is_err());
        }
    }
}
