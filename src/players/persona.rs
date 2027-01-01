use crate::base::{ComfortError, ComfortResult};
use crate::inventory::Outfit;
use crate::text::TextRules;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What friends are told about a player who is in a world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    #[default]
    Online,
    Busy,
    Away,
}
impl Presence {
    pub const ALL: [Self; 3] = [Self::Online, Self::Busy, Self::Away];
    pub fn name(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Busy => "busy",
            Self::Away => "away",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// Something beside or around a name that a player has earned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Title {
    /// The badge of the client for a high level.
    Badge,
    /// The name in black.
    BlackName,
    /// Words after the name, for a mission.
    GardenKeeper,
    /// Words after the name, for an achievement.
    GreenFingers,
    TownPlanner,
    OldSalt,
    Curator,
}
impl Title {
    pub const ALL: [Self; 7] = [
        Self::Badge,
        Self::BlackName,
        Self::GardenKeeper,
        Self::GreenFingers,
        Self::TownPlanner,
        Self::OldSalt,
        Self::Curator,
    ];
    /// The level it takes, as in Wureta. None if a mission or an achievement gives it.
    pub fn level(self) -> Option<u32> {
        match self {
            Self::Badge => Some(125),
            Self::BlackName => Some(250),
            Self::GardenKeeper
            | Self::GreenFingers
            | Self::TownPlanner
            | Self::OldSalt
            | Self::Curator => None,
        }
    }
    /// The achievement that gives it, if one does.
    pub fn feat(self) -> Option<&'static str> {
        match self {
            Self::GreenFingers => Some("harvested-1"),
            Self::TownPlanner => Some("placed-2"),
            Self::OldSalt => Some("caught-2"),
            Self::Curator => Some("kinds-3"),
            _ => None,
        }
    }
    /// Words that stand after the name. Only one title of this kind can be worn.
    pub fn suffix(self) -> Option<&'static str> {
        match self {
            Self::GardenKeeper => Some("the Garden Keeper"),
            Self::GreenFingers => Some("the Green Fingers"),
            Self::TownPlanner => Some("the Town Planner"),
            Self::OldSalt => Some("the Old Salt"),
            Self::Curator => Some("the Curator"),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Badge => "badge",
            Self::BlackName => "black",
            Self::GardenKeeper => "gardener",
            Self::GreenFingers => "green",
            Self::TownPlanner => "planner",
            Self::OldSalt => "salt",
            Self::Curator => "curator",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Badge => "Level 125",
            Self::BlackName => "Black Name",
            Self::GardenKeeper => "Garden Keeper",
            Self::GreenFingers => "Green Fingers",
            Self::TownPlanner => "Town Planner",
            Self::OldSalt => "Old Salt",
            Self::Curator => "Curator",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }
}

/// What a player has chosen about themselves. Only status and titles are for others.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Persona {
    pub presence: Presence,
    worn: BTreeSet<Title>,
    notes: [String; Persona::PAGES],
    /// Names of worlds, the oldest first.
    favorites: Vec<String>,
    /// Clothes under a name. What is not in the bag any more is left out when they are worn.
    outfits: Vec<(String, Outfit)>,
}
impl Persona {
    pub const PAGES: usize = 5;
    /// One page of the notebook.
    pub const NOTE: TextRules = TextRules::line(0, 256);

    /// Written for a new line, because clients cannot type one. Wureta has `<CR>`, which
    /// does not come back from a form, since dialogs may not hold these brackets.
    pub const BREAK: &str = "(CR)";

    pub const FAVORITES: usize = 12;
    pub const OUTFITS: usize = 6;

    pub fn favorites(&self) -> &[String] {
        &self.favorites
    }
    /// Notes a world, or says that it is on the list already.
    pub fn keep(&mut self, world: &str) -> ComfortResult<bool> {
        if self.favorites.iter().any(|w| w == world) {
            return Ok(false);
        }
        if self.favorites.len() >= Self::FAVORITES {
            return Err(ComfortError::limit_exceeded(
                "you have 12 favorite worlds, remove one first",
            ));
        }
        self.favorites.push(world.into());
        Ok(true)
    }
    /// Removing twice changes nothing more.
    pub fn forget(&mut self, world: &str) -> bool {
        let before = self.favorites.len();
        self.favorites.retain(|w| w != world);
        self.favorites.len() < before
    }
    pub fn outfits(&self) -> &[(String, Outfit)] {
        &self.outfits
    }
    pub fn outfit(&self, name: &str) -> Option<Outfit> {
        let same = |o: &&(String, Outfit)| o.0.eq_ignore_ascii_case(name);
        self.outfits.iter().find(same).map(|o| o.1)
    }
    /// Keeps clothes under a name, in place of others with the same one.
    pub fn save_outfit(&mut self, name: &str, outfit: Outfit) -> ComfortResult<()> {
        let plain = name.bytes().all(|b| b.is_ascii_alphanumeric());
        if !plain || !(1..=16).contains(&name.len()) {
            let text = "a name has 1 to 16 letters and digits";
            return Err(ComfortError::validation(text));
        }
        if outfit == Outfit::default() {
            return Err(ComfortError::validation("you wear nothing special"));
        }
        let same = |o: &&mut (String, Outfit)| o.0.eq_ignore_ascii_case(name);
        if let Some(old) = self.outfits.iter_mut().find(same) {
            old.1 = outfit;
            return Ok(());
        }
        if self.outfits.len() >= Self::OUTFITS {
            return Err(ComfortError::limit_exceeded(
                "you have 6 outfits, remove one first",
            ));
        }
        self.outfits.push((name.into(), outfit));
        Ok(())
    }
    pub fn drop_outfit(&mut self, name: &str) -> bool {
        let before = self.outfits.len();
        self.outfits.retain(|o| !o.0.eq_ignore_ascii_case(name));
        self.outfits.len() < before
    }

    /// Whether it was earned is asked every time, so a title can never be shown without it.
    pub fn shows(&self, title: Title, earned: impl Fn(Title) -> bool) -> bool {
        self.worn.contains(&title) && earned(title)
    }
    /// Puts a title on or takes it off, and tells which.
    pub fn toggle(&mut self, title: Title, earned: impl Fn(Title) -> bool) -> ComfortResult<bool> {
        if !earned(title) {
            return Err(ComfortError::forbidden("you have not earned this title"));
        }
        let on = !self.worn.remove(&title);
        if on {
            if title.suffix().is_some() {
                self.worn.retain(|t| t.suffix().is_none());
            }
            self.worn.insert(title);
        }
        Ok(on)
    }
    /// Empty for a page that does not exist.
    pub fn note(&self, page: usize) -> &str {
        self.notes.get(page).map_or("", String::as_str)
    }
    pub fn write(&mut self, page: usize, text: &str) -> ComfortResult<()> {
        Self::NOTE.check(text)?;
        let note = self.notes.get_mut(page);
        *note.ok_or_else(|| ComfortError::not_found("page"))? =
            text.trim().replace("<CR>", Self::BREAK);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_need_their_level_and_are_worn_by_choice() {
        let mut p = Persona::default();
        let at = |level: u32| move |t: Title| t.level().is_some_and(|n| level >= n);
        assert!(p.toggle(Title::Badge, at(124)).is_err());
        assert!(!p.shows(Title::Badge, at(200)), "earned, but not chosen");
        assert!(p.toggle(Title::Badge, at(125)).unwrap());
        assert!(p.shows(Title::Badge, at(125)) && !p.shows(Title::Badge, at(124)));
        assert!(p.toggle(Title::BlackName, at(249)).is_err());
        assert!(p.toggle(Title::GardenKeeper, at(1000)).is_err());
        assert!(!p.toggle(Title::Badge, at(125)).unwrap());
        assert_eq!(p, Persona::default());
        for t in Title::ALL {
            assert_eq!(Title::parse(t.name()), Some(t));
        }
    }

    #[test]
    fn titles_from_achievements_take_their_feat_and_only_one_suffix_is_worn() {
        let feat = |t: Title| t.feat().is_some();
        for (t, id) in [
            (Title::GreenFingers, "harvested-1"),
            (Title::TownPlanner, "placed-2"),
            (Title::OldSalt, "caught-2"),
            (Title::Curator, "kinds-3"),
        ] {
            assert_eq!(t.feat(), Some(id));
            assert_eq!(t.level(), None);
            assert!(t.suffix().is_some());
        }
        for t in [Title::Badge, Title::BlackName, Title::GardenKeeper] {
            assert_eq!(t.feat(), None);
        }
        let mut p = Persona::default();
        p.toggle(Title::GardenKeeper, |_| true).unwrap();
        p.toggle(Title::GreenFingers, feat).unwrap();
        p.toggle(Title::TownPlanner, feat).unwrap();
        let worn = Title::ALL.into_iter().filter(|t| p.shows(*t, feat));
        assert_eq!(worn.count(), 1);
        assert!(p.shows(Title::TownPlanner, feat));
        // A suffix that is not earned any more is not shown.
        assert!(!p.shows(Title::TownPlanner, |_| false));
        assert!(p.toggle(Title::OldSalt, |_| false).is_err());
    }

    #[test]
    fn favorites_and_outfits_are_bounded_and_repeating_changes_nothing() {
        let mut p = Persona::default();
        for n in 0..Persona::FAVORITES {
            assert!(p.keep(&format!("W{n}")).unwrap());
        }
        assert!(!p.keep("W3").unwrap(), "a full list still knows its worlds");
        assert!(p.keep("MORE").is_err() && !p.forget("MORE"));
        assert!(p.forget("W3") && !p.forget("W3"));
        assert!(p.keep("MORE").unwrap());
        assert_eq!(p.favorites().len(), Persona::FAVORITES);
        let mut hat = Outfit::default();
        assert!(p.save_outfit("none", hat).is_err());
        hat[0] = 48;
        for n in 0..Persona::OUTFITS {
            p.save_outfit(&format!("Set{n}"), hat).unwrap();
        }
        assert!(p.save_outfit("more", hat).is_err() && p.save_outfit("a b", hat).is_err());
        hat[0] = 50;
        p.save_outfit("SET1", hat).unwrap();
        assert_eq!((p.outfit("set1"), p.outfits().len()), (Some(hat), 6));
        assert!(p.drop_outfit("set1") && !p.drop_outfit("set1"));
        // Records of before have neither.
        let old: Persona = serde_json::from_str(r#"{"presence":"busy"}"#).unwrap();
        assert!(old.favorites().is_empty() && old.outfits().is_empty());
    }

    #[test]
    fn notes_have_five_bounded_pages() {
        let mut p = Persona::default();
        p.write(4, " harbor at noon ").unwrap();
        assert_eq!(
            (p.note(4), p.note(0), p.note(9)),
            ("harbor at noon", "", "")
        );
        assert!(p.write(5, "x").is_err());
        assert!(p.write(0, &"x".repeat(257)).is_err());
        assert!(p.write(0, "a\nb").is_err());
        p.write(4, "a<CR>b").unwrap();
        assert_eq!(p.note(4), "a(CR)b");
        p.write(4, "").unwrap();
        assert_eq!(p, Persona::default());
    }
}
