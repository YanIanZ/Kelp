//! Runtime-only world listings. Comfort owns player membership and world instances.
use super::{variant, Argument};
use comfort::prelude::*;
use std::{
    collections::{hash_map::DefaultHasher, BTreeMap, BTreeSet},
    fmt::Write,
    hash::{Hash, Hasher},
};

const GREEN: u32 = 1185555199;
const PURPLE: u32 = 3529161471;
const GREY: u32 = 3417414143;
/// Rows of a part of the menu.
const SHOWN: usize = 8;
/// Name, players inside and color.
type Row = (String, usize, u32);
const PUBLIC: [&str; 2] = ["KELP", "REEF"];
const MAX_CREATED: usize = 32;
const PER_ACCOUNT: usize = 4;

#[derive(Default)]
pub(crate) struct Directory {
    owners: BTreeMap<WorldId, AccountId>,
    /// Worlds only their owner sees in the menu. Anyone can still enter by name.
    unlisted: BTreeSet<WorldId>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Home,
    Categories,
    Busy,
    Mine,
    Random,
    Favorites,
}

/// Worlds that the menu knows from the player.
#[derive(Clone, Copy, Default)]
pub(crate) struct Known<'a> {
    pub favorites: &'a [String],
    /// The last visit first.
    pub visited: &'a [String],
    /// Another number, another choice of random worlds.
    pub seed: u64,
}

impl Page {
    pub(crate) fn button(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let first = lines.next()?;
        let value = if first == "action|world_button" {
            lines.next()?.split_once('|')?.1
        } else {
            first.strip_prefix("action|world_button|")?
        };
        if lines.any(|line| !line.is_empty()) {
            return None;
        }
        match value {
            "_catselect_" => Some(Self::Categories),
            "w1_" => Some(Self::Home),
            "w2_" => Some(Self::Busy),
            "w3_" => Some(Self::Mine),
            "w4_" => Some(Self::Random),
            "w5_" => Some(Self::Favorites),
            _ => None,
        }
    }
}

pub(crate) fn destination(text: &str) -> Option<WorldId> {
    let mut names = text.lines().filter_map(|line| line.strip_prefix("name|"));
    let name = names.next()?;
    let mut actions = text.lines().filter(|line| line.starts_with("action|"));
    if actions.next() != Some("action|join_request")
        || actions.next().is_some()
        || names.next().is_some()
        || !(1..=24).contains(&name.len())
        || !name.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    WorldId::parse(if name.eq_ignore_ascii_case("START") {
        "KELP"
    } else {
        name
    })
    .ok()
}

impl Directory {
    pub(crate) fn allowed(&self, id: &WorldId, account: AccountId) -> bool {
        PUBLIC.contains(&id.as_str())
            || self.owners.contains_key(id)
            || (self.owners.len() < MAX_CREATED
                && self.owners.values().filter(|&&a| a == account).count() < PER_ACCOUNT)
    }

    /// Shared worlds that nobody can own.
    pub(crate) fn public(id: &WorldId) -> bool {
        PUBLIC.contains(&id.as_str())
    }

    pub(crate) fn may_own_more(&self, account: AccountId) -> bool {
        self.owners.values().filter(|&&a| a == account).count() < PER_ACCOUNT
    }
    /// Number of worlds, without those that only their owner sees in the menu.
    pub(crate) fn owned(&self, account: AccountId, unlisted: bool) -> usize {
        let mine = self.owners.iter().filter(|(_, a)| **a == account);
        mine.filter(|(id, _)| unlisted || !self.unlisted.contains(*id))
            .count()
    }
    #[cfg(test)]
    pub(crate) fn owner(&self, id: &WorldId) -> Option<AccountId> {
        self.owners.get(id).copied()
    }
    pub(crate) fn set_owner(&mut self, id: &WorldId, account: AccountId) {
        if !Self::public(id) {
            self.owners.insert(id.clone(), account);
        }
    }
    /// The world was not created after all.
    pub(crate) fn release(&mut self, id: &WorldId) {
        self.owners.remove(id);
    }
    pub(crate) fn is_unlisted(&self, id: &WorldId) -> bool {
        self.unlisted.contains(id)
    }
    pub(crate) fn set_listed(&mut self, id: &WorldId, listed: bool) {
        if listed {
            self.unlisted.remove(id);
        } else {
            self.unlisted.insert(id.clone());
        }
    }

    pub(crate) fn entered(&mut self, id: WorldId, account: AccountId) {
        if !PUBLIC.contains(&id.as_str()) {
            self.owners.entry(id).or_insert(account);
        }
    }

    /// Worlds a player may see, whether they own them, and players inside. The fullest
    /// come first.
    pub(crate) fn worlds(
        &self,
        state: &EngineState,
        account: AccountId,
    ) -> Vec<(&str, bool, usize)> {
        let mut counts = BTreeMap::new();
        for player in state.players.values() {
            *counts.entry(player.world_id.as_str()).or_insert(0usize) += 1;
        }
        let mut rows: Vec<_> = PUBLIC
            .into_iter()
            .map(|n| (n, false))
            .chain(
                self.owners
                    .iter()
                    .filter(|(id, owner)| **owner == account || !self.unlisted.contains(*id))
                    .map(|(id, &owner)| (id.as_str(), owner == account)),
            )
            .map(|(name, mine)| (name, mine, counts.get(name).copied().unwrap_or(0)))
            .collect();
        rows.sort_unstable_by_key(|&(name, _, n)| (std::cmp::Reverse(n), name));
        rows
    }

    /// Whether the menu shows a world to a player.
    pub(crate) fn shows(&self, id: &WorldId, account: AccountId) -> bool {
        let owner = self.owners.get(id);
        Self::public(id) || owner.is_some_and(|o| *o == account || !self.unlisted.contains(id))
    }
    /// Those of these worlds that are still there, and players inside. Nobody is counted in a
    /// world that the menu does not show to this player.
    pub(crate) fn favorites(
        &self,
        state: &EngineState,
        account: AccountId,
        names: &[String],
    ) -> Vec<(String, usize)> {
        let all = names.iter().filter_map(|name| {
            let id = WorldId::parse(name).ok()?;
            (Self::public(&id) || self.owners.contains_key(&id)).then_some(id)
        });
        let inside = |id: &WorldId| {
            let players = state.players.values().filter(|p| p.world_id == *id);
            players.filter(|_| self.shows(id, account)).count()
        };
        all.map(|id| (id.as_str().to_owned(), inside(&id)))
            .collect()
    }

    pub(crate) fn menu(
        &self,
        state: &EngineState,
        account: AccountId,
        page: Page,
        known: Known,
    ) -> Vec<u8> {
        let favorites = self.favorites(state, account, known.favorites);
        let mut out = String::new();
        if page == Page::Categories {
            for (title, key) in [
                ("Default", "w1_"),
                ("Top Worlds", "w2_"),
                ("Random", "w4_"),
                ("Your Worlds", "w3_"),
                ("Favorites", "w5_"),
            ] {
                writeln!(out, "add_button|{title}|{key}|0.7|{PURPLE}|").unwrap();
            }
        } else {
            out.push_str("add_filter|\nset_max_rows|8|\n");
            let mut rows = self.worlds(state, account);
            let color = |mine| if mine { GREEN } else { PURPLE };
            let draw = |rows: &[(&'_ str, bool, usize)], most: usize| -> Vec<_> {
                let rows = rows.iter().take(most);
                rows.map(|&(name, mine, n)| (name.to_owned(), n, color(mine)))
                    .collect()
            };
            let list = |rows: &[(String, usize)], color: u32| -> Vec<_> {
                let rows = rows.iter();
                rows.map(|(name, n)| (name.clone(), *n, color)).collect()
            };
            let mine: Vec<_> = rows.iter().copied().filter(|r| r.1).collect();
            let mut parts: Vec<(&str, Vec<Row>)> = match page {
                Page::Home => {
                    rows.retain(|r| !r.1);
                    vec![
                        ("Top Worlds:", draw(&rows, SHOWN)),
                        ("My Worlds:", draw(&mine, PER_ACCOUNT)),
                        ("Favorites:", list(&favorites, GREEN)),
                    ]
                }
                Page::Busy => vec![("Top Worlds:", draw(&rows, MAX_CREATED + PUBLIC.len()))],
                Page::Random => {
                    rows.sort_by_cached_key(|(name, ..)| {
                        let mut h = DefaultHasher::new();
                        (known.seed, name).hash(&mut h);
                        h.finish()
                    });
                    vec![("Random Worlds:", draw(&rows, SHOWN))]
                }
                Page::Mine if mine.is_empty() => vec![("You don't have any worlds.", vec![])],
                Page::Mine => vec![("My Worlds:", draw(&mine, PER_ACCOUNT))],
                Page::Favorites if favorites.is_empty() => {
                    vec![("Type /favorite add in a world", vec![])]
                }
                Page::Favorites => vec![("Favorites:", list(&favorites, GREEN))],
                Page::Categories => unreachable!(),
            };
            if matches!(page, Page::Home | Page::Busy | Page::Random) {
                let visited = self.favorites(state, account, known.visited);
                parts.push(("Recently Visited Worlds:", list(&visited, GREY)));
            }
            // A heading over nothing is left out. The others say why there is nothing.
            parts.retain(|(heading, rows)| !rows.is_empty() || !heading.ends_with(':'));
            for (heading, rows) in parts {
                writeln!(out, "add_heading|{heading}<CR>|").unwrap();
                for (name, n, color) in rows {
                    writeln!(out, "add_floater|{name}|{n}|0.45|{color}").unwrap();
                }
            }
        }
        variant(&[
            Argument::Text("OnRequestWorldSelectMenu"),
            Argument::Text(&out),
            Argument::Signed(0),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_only_limits_creation() {
        let mut directory = Directory::default();
        for n in 0..MAX_CREATED {
            let id = WorldId::parse(format!("QA{n}")).unwrap();
            let owner = AccountId::new((n / PER_ACCOUNT + 1) as u64).unwrap();
            assert!(directory.allowed(&id, owner));
            directory.entered(id, owner);
            if n + 1 == PER_ACCOUNT {
                assert!(!directory.allowed(&WorldId::parse("EXTRA").unwrap(), owner));
            }
        }
        let visitor = AccountId::new(99).unwrap();
        assert!(directory.allowed(&WorldId::parse("QA0").unwrap(), visitor));
        assert!(directory.allowed(&WorldId::parse("REEF").unwrap(), visitor));
        assert!(!directory.allowed(&WorldId::parse("EXTRA").unwrap(), visitor));
    }

    #[test]
    fn favorites_come_first_once_and_tell_nothing_about_hidden_worlds() {
        let engine = ComfortEngine::new(ComfortConfig::default()).unwrap();
        let state = engine.state();
        let mut directory = Directory::default();
        let (mine, visitor) = (AccountId::new(1).unwrap(), AccountId::new(2).unwrap());
        let id = |name: &str| WorldId::parse(name).unwrap();
        for name in ["OPEN", "SECRET"] {
            directory.entered(id(name), mine);
        }
        directory.set_listed(&id("SECRET"), false);
        assert!(directory.shows(&id("SECRET"), mine) && !directory.shows(&id("SECRET"), visitor));
        assert!(!directory.shows(&id("GONE"), visitor) && directory.shows(&id("REEF"), visitor));
        let names = ["REEF", "OPEN", "GONE"].map(String::from);
        let drawn = |page, names: &[String]| {
            let known = Known {
                favorites: names,
                visited: names,
                seed: 7,
            };
            let menu = directory.menu(state, visitor, page, known);
            String::from_utf8_lossy(&menu).into_owned()
        };
        let home = drawn(Page::Home, &names);
        // A favorite that was visited is in all three parts, as in the original.
        for name in ["REEF", "OPEN"] {
            assert_eq!(home.matches(&format!("add_floater|{name}|")).count(), 3);
        }
        let at = |part: &str| home.find(part).unwrap();
        assert!(at("Top Worlds:") < at("Favorites:"));
        assert!(at("Favorites:") < at("Recently Visited Worlds:"));
        assert!(!home.contains("GONE") && !home.contains("SECRET"));
        let fresh = drawn(Page::Home, &[]);
        assert!(!fresh.contains("Favorites") && !fresh.contains("Visited"));
        assert!(drawn(Page::Random, &[]).contains("Random Worlds:"));
        assert!(drawn(Page::Mine, &[]).contains("You don't have any worlds."));
        assert!(drawn(Page::Favorites, &[]).contains("/favorite add"));
        assert_eq!(
            Page::button("action|world_button\nname|w5_").map(|p| p == Page::Favorites),
            Some(true)
        );
    }
}
