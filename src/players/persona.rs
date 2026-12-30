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
}
impl Title {
    pub const ALL: [Self; 2] = [Self::Badge, Self::BlackName];
    /// What it takes, as in Wureta.
    pub fn level(self) -> u32 {
        match self {
            Self::Badge => 125,
            Self::BlackName => 250,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Badge => "badge",
            Self::BlackName => "black",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Badge => "Level 125",
            Self::BlackName => "Black Name",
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

    /// The level is checked here as well, so a title can never be shown without it.
    pub fn shows(&self, title: Title, level: u32) -> bool {
        level >= title.level() && self.worn.contains(&title)
    }
    /// Puts a title on or takes it off, and tells which.
    pub fn toggle(&mut self, title: Title, level: u32) -> ComfortResult<bool> {
        if level < title.level() {
            let text = format!("this title needs level {}", title.level());
            return Err(ComfortError::forbidden(text));
        }
        let on = !self.worn.remove(&title);
        if on {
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
        assert!(p.toggle(Title::Badge, 124).is_err());
        assert!(!p.shows(Title::Badge, 200), "earned, but not chosen");
        assert!(p.toggle(Title::Badge, 125).unwrap());
        assert!(p.shows(Title::Badge, 125) && !p.shows(Title::Badge, 124));
        assert!(p.toggle(Title::BlackName, 249).is_err());
        assert!(!p.toggle(Title::Badge, 125).unwrap());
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
