use super::{AssetKind, AssetManifest};
use crate::base::{ComfortError, ComfortResult, DefId, Vec2};
use serde::{Deserialize, Serialize};

/// Presentation request for clients. Carries no game state.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cue {
    Sound(SoundCue),
    /// Background music, or silence.
    Music(Option<String>),
    Particle {
        asset: String,
        at: Vec2,
        count: u16,
    },
    Animation {
        asset: String,
        at: Vec2,
    },
    /// Percentages of normal brightness and full tint.
    Light {
        brightness: u8,
        tint: crate::text::Rgba,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SoundCue {
    pub asset: String,
    /// `None` plays without position.
    pub at: Option<Vec2>,
    /// 0 to 100.
    pub volume: u8,
    /// 50 to 200.
    pub pitch: u8,
    pub looping: bool,
}

impl SoundCue {
    pub fn new(asset: &str) -> Self {
        Self {
            asset: asset.into(),
            at: None,
            volume: 100,
            pitch: 100,
            looping: false,
        }
    }
    pub fn at(mut self, at: Vec2) -> Self {
        self.at = Some(at);
        self
    }
    pub fn volume(mut self, percent: u8) -> Self {
        self.volume = percent;
        self
    }
    pub fn pitch(mut self, percent: u8) -> Self {
        self.pitch = percent;
        self
    }
    pub fn looping(mut self) -> Self {
        self.looping = true;
        self
    }
}

impl Cue {
    /// Checks ranges and that the asset exists with the right type.
    pub fn validate(&self, assets: &AssetManifest) -> ComfortResult<()> {
        let bad = || ComfortError::validation("cue settings out of range");
        match self {
            Self::Sound(s) => {
                if s.volume > 100
                    || !(50..=200).contains(&s.pitch)
                    || s.at.is_some_and(|p| !p.is_finite())
                {
                    return Err(bad());
                }
                assets.require(&s.asset, AssetKind::Sound).map(drop)
            }
            Self::Music(asset) => asset
                .iter()
                .try_for_each(|a| assets.require(a, AssetKind::Music).map(drop)),
            Self::Particle { asset, at, count } if at.is_finite() && (1..=500).contains(count) => {
                assets.require(asset, AssetKind::Particle).map(drop)
            }
            Self::Animation { asset, at } if at.is_finite() => {
                assets.require(asset, AssetKind::Animation).map(drop)
            }
            Self::Light { brightness, .. } if *brightness <= 200 => Ok(()),
            _ => Err(bad()),
        }
    }
}

/// Weather is a set of cues plus an optional effect on everyone outdoors.
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherDefinition {
    pub id: DefId,
    pub name: String,
    pub cues: Vec<Cue>,
    pub effect: Option<DefId>,
    /// Horizontal force in tiles per second squared.
    pub wind: f32,
}

impl WeatherDefinition {
    pub fn new(id: &str, name: &str) -> ComfortResult<Self> {
        Ok(Self {
            id: DefId::parse(id)?,
            name: name.into(),
            cues: Vec::new(),
            effect: None,
            wind: 0.0,
        })
    }
    pub fn cue(mut self, cue: Cue) -> Self {
        self.cues.push(cue);
        self
    }
    pub fn wind(mut self, force: f32) -> Self {
        self.wind = force;
        self
    }
    pub fn effect(mut self, id: DefId) -> Self {
        self.effect = Some(id);
        self
    }
    pub fn validate(
        &self,
        assets: &AssetManifest,
        effects: &super::EffectRegistry,
    ) -> ComfortResult<()> {
        if !self.wind.is_finite() || self.wind.abs() > 40.0 {
            return Err(ComfortError::validation("wind out of range"));
        }
        self.effect
            .iter()
            .try_for_each(|e| effects.get(e).map(drop))?;
        self.cues.iter().try_for_each(|c| c.validate(assets))
    }
}
