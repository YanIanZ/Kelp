use crate::base::{ComfortError, ComfortResult};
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
}
impl Title {
    pub const ALL: [Self; 3] = [Self::Badge, Self::BlackName, Self::GardenKeeper];
    /// The level it takes, as in Wureta. None if a mission gives it.
    pub fn level(self) -> Option<u32> {
        match self {
            Self::Badge => Some(125),
            Self::BlackName => Some(250),
            Self::GardenKeeper => None,
        }
    }
    /// Words that stand after the name. Only one title of this kind can be worn.
    pub fn suffix(self) -> Option<&'static str> {
        (self == Self::GardenKeeper).then_some("the Garden Keeper")
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Badge => "badge",
            Self::BlackName => "black",
            Self::GardenKeeper => "gardener",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Badge => "Level 125",
            Self::BlackName => "Black Name",
            Self::GardenKeeper => "Garden Keeper",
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
}
impl Persona {
    pub const PAGES: usize = 5;
    /// One page of the notebook.
    pub const NOTE: TextRules = TextRules::line(0, 256);

    /// Written for a new line, because clients cannot type one. Wureta has `<CR>`, which
    /// does not come back from a form, since dialogs may not hold these brackets.
    pub const BREAK: &str = "(CR)";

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
