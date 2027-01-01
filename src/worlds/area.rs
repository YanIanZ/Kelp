use super::{Tile, World};
use crate::base::{AccountId, ComfortError, ComfortResult, TilePos};
use crate::permissions::{Access, WorldAction};
use comfort::prelude::TileFlags;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

/// Tiles around a lock that belong to whoever placed it. It is part of the detail of the lock, so
/// it is stored with it and gone with it. Inside, its rules replace those of the world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    pub owner: AccountId,
    /// Of the owner, for players who are kept out.
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub members: BTreeMap<AccountId, String>,
    /// When the access of a member ends, in milliseconds. The server takes them off the list
    /// then. That is a change like any other, so a replay does not depend on the clock.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub until: BTreeMap<AccountId, u64>,
    /// Everyone may build here.
    #[serde(default)]
    pub open: bool,
    /// Leaves out tiles with nothing in them.
    #[serde(default)]
    pub skips_air: bool,
    /// Everyone but the owner either only builds or only breaks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<Only>,
    /// Whether that is also true for members.
    #[serde(default)]
    pub limits_members: bool,
    /// Numbers of the tiles in ascending order, counted row by row. The lock is not among them.
    #[serde(default)]
    pub tiles: Vec<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Only {
    Building,
    Breaking,
}

impl Area {
    /// Clients draw no more, and the list is part of every map.
    pub const MAX_MEMBERS: usize = 26;

    pub fn new(owner: AccountId, name: &str) -> Self {
        Self {
            owner,
            name: name.into(),
            members: BTreeMap::new(),
            until: BTreeMap::new(),
            open: false,
            skips_air: false,
            only: None,
            limits_members: false,
            tiles: Vec::new(),
        }
    }
    /// Takes somebody off the list.
    pub fn remove(&mut self, account: AccountId) {
        self.members.remove(&account);
        self.until.remove(&account);
    }
    /// Members whose time is over.
    pub fn over(&self, now: u64) -> impl Iterator<Item = AccountId> + '_ {
        let over = self.until.iter().filter(move |(_, end)| **end <= now);
        over.map(|(account, _)| *account)
    }
    pub fn covers(&self, tile: u16) -> bool {
        self.tiles.binary_search(&tile).is_ok()
    }
    /// What somebody may do on the tiles, as long as the world does not know better.
    pub fn allows(&self, account: AccountId, action: WorldAction) -> bool {
        if account == self.owner {
            return true;
        }
        let member = self.members.contains_key(&account);
        if member && !self.limits_members {
            return true;
        }
        if !self.open && !member {
            return false;
        }
        match (self.only, action) {
            (None, _) | (_, WorldAction::InteractProtected) => true,
            (Some(only), WorldAction::Place) => only == Only::Building,
            (Some(only), WorldAction::Break) => only == Only::Breaking,
            _ => false,
        }
    }
    pub(super) fn denied(&self) -> ComfortError {
        ComfortError::forbidden(format!("That area is owned by {}", self.name))
    }
}

impl World {
    /// Only its owner and the owner of the world change a lock or break it.
    pub fn manages(&self, account: AccountId, area: &Area) -> ComfortResult<()> {
        match self.access().level(account) {
            Access::Owner => Ok(()),
            level if level != Access::None && account == area.owner => Ok(()),
            _ => Err(area.denied()),
        }
    }
    /// What an area says about a tile, for everyone whom the world lets in and does not belong
    /// to. Nothing if there is no lock.
    pub(super) fn area_permits(
        &self,
        account: AccountId,
        action: WorldAction,
        p: TilePos,
    ) -> Option<ComfortResult<()>> {
        if matches!(self.access().level(account), Access::None | Access::Owner) {
            return None;
        }
        let (lock, area) = self.area_at(p)?;
        let may = match lock == p {
            true => account == area.owner,
            false => area.allows(account, action),
        };
        Some(if may { Ok(()) } else { Err(area.denied()) })
    }
    pub fn index(&self, p: TilePos) -> Option<u16> {
        let d = self.dimensions();
        let index = i64::from(p.y) * i64::from(d.width()) + i64::from(p.x);
        d.contains(p).then(|| u16::try_from(index).ok()).flatten()
    }
    pub fn position(&self, index: u16) -> TilePos {
        let width = i32::from(self.dimensions().width());
        TilePos::new(i32::from(index) % width, i32::from(index) / width)
    }
    pub fn areas(&self) -> impl Iterator<Item = (TilePos, &Area)> {
        let all = self.details().iter();
        all.filter_map(|(p, d)| Some((*p, d.area.as_deref()?)))
    }
    /// The lock whose area a tile belongs to, which also has its own tile.
    pub fn area_at(&self, p: TilePos) -> Option<(TilePos, &Area)> {
        let index = self.index(p)?;
        self.areas()
            .find(|(lock, area)| *lock == p || area.covers(index))
    }

    /// The nearest free tiles that a lock can reach, at most `most`. Locks, protected tiles and
    /// tiles of other areas are in the way. `skips_air` leaves out empty tiles, and does not go
    /// through them either.
    pub fn reach(&self, lock: TilePos, most: usize, skips_air: bool) -> ComfortResult<Vec<u16>> {
        let index = |p| self.index(p);
        if index(lock).is_none() {
            return Err(ComfortError::validation("world too large for locks"));
        }
        let mut taken: BTreeSet<u16> = BTreeSet::new();
        for (p, area) in self.areas() {
            taken.extend(index(p));
            if p != lock {
                taken.extend(&area.tiles);
            }
        }
        let free = |t: &Tile| {
            let empty = t.fg.is_air() && t.bg.is_air();
            !t.has(TileFlags::PROTECTED) && !(skips_air && empty)
        };
        let far = |p: TilePos| {
            let (x, y) = (i64::from(p.x - lock.x), i64::from(p.y - lock.y));
            x * x + y * y
        };
        let mut open = BinaryHeap::from([Reverse((0, lock.y, lock.x))]);
        let mut seen = BTreeSet::from([lock]);
        let mut found = Vec::new();
        while let Some(Reverse((_, y, x))) = open.pop().filter(|_| most > 0) {
            let here = TilePos::new(x, y);
            if here != lock {
                found.extend(index(here));
                if found.len() == most {
                    break;
                }
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let next = TilePos::new(x + dx, y + dy);
                let usable = self.tile(next).is_some_and(|t| free(&t))
                    && index(next).is_some_and(|i| !taken.contains(&i));
                if usable && seen.insert(next) {
                    open.push(Reverse((far(next), next.y, next.x)));
                }
            }
        }
        found.sort_unstable();
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::{Dimensions, TileId, WorldId};
    use crate::worlds::{Authority, TileDetail};

    fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }
    fn world() -> World {
        World::new(
            WorldId::parse("AREA").unwrap(),
            Dimensions::new(20, 10).unwrap(),
        )
    }
    fn put(world: &mut World, p: TilePos, tile: Tile, area: Option<Area>) {
        let mut tx = world.begin(1);
        tx.set(world, p, tile).unwrap();
        if let Some(area) = area {
            let detail = TileDetail {
                area: Some(Box::new(area)),
                ..TileDetail::default()
            };
            tx.set_detail(world, p, Some(detail)).unwrap();
        }
        world.commit(tx, Authority::Server).unwrap();
    }
    fn at(x: i32, y: i32) -> TilePos {
        TilePos::new(x, y)
    }

    #[test]
    fn a_lock_takes_the_nearest_free_tiles() {
        let mut w = world();
        let lock = at(5, 5);
        let four = w.reach(lock, 4, false).unwrap();
        assert_eq!(four, [85, 104, 106, 125]);
        // Something protected is in the way, and what is behind it is reached around it.
        let door = Tile::solid(TileId(6)).with_flag(TileFlags::PROTECTED);
        put(&mut w, at(6, 5), door, None);
        let ten = w.reach(lock, 10, false).unwrap();
        assert!(ten.len() == 10 && !ten.contains(&106) && !ten.contains(&105));
        // Nothing but air around it.
        assert!(w.reach(lock, 10, true).unwrap().is_empty());
        for x in [2, 3, 4] {
            put(&mut w, at(x, 5), Tile::solid(TileId(2)), None);
        }
        assert_eq!(w.reach(lock, 10, true).unwrap(), [102, 103, 104]);
        assert!(w.reach(lock, 0, false).unwrap().is_empty());
        // In a corner, and larger than the world.
        assert_eq!(w.reach(at(0, 0), 2, false).unwrap(), [1, 20]);
        assert_eq!(w.reach(at(0, 0), 5000, false).unwrap().len(), 198);
    }

    #[test]
    fn areas_do_not_overlap_and_their_rules_replace_those_of_the_world() {
        use WorldAction::*;
        let mut w = world();
        w.claim(who(1)).unwrap();
        let mut area = Area::new(who(2), "Bravo");
        area.members.insert(who(3), "Charlie".into());
        area.tiles = w.reach(at(5, 5), 4, false).unwrap();
        put(
            &mut w,
            at(5, 5),
            Tile::solid(TileId(202)),
            Some(area.clone()),
        );
        let other = w.reach(at(7, 5), 20, false).unwrap();
        assert!(area.tiles.iter().all(|t| !other.contains(t)) && !other.contains(&105));
        // The lock itself may take its own tiles again.
        assert_eq!(w.reach(at(5, 5), 4, false).unwrap(), area.tiles);

        let inside = Some(at(4, 5));
        for (account, may) in [(1, true), (2, true), (3, true), (4, false)] {
            for action in [Place, Break, ModifyObjects] {
                let done = w.check_action(who(account), action, inside);
                assert_eq!(done.is_ok(), may, "{account} {action:?}");
            }
            // The lock belongs to its owner alone, and to the owner of the world.
            let done = w.check_action(who(account), Break, Some(at(5, 5)));
            assert_eq!(done.is_ok(), account < 3);
            assert_eq!(w.check_build(who(account), at(4, 5)).is_ok(), may);
        }
        // Outside of it nothing changed.
        assert!(w.check_action(who(2), Place, Some(at(9, 9))).is_err());

        let mut limited = area;
        (limited.open, limited.only) = (true, Some(Only::Breaking));
        assert!(limited.allows(who(3), Place) && !limited.allows(who(4), Place));
        limited.limits_members = true;
        put(&mut w, at(5, 5), Tile::solid(TileId(4994)), Some(limited));
        assert!(w.check_action(who(4), Break, inside).is_ok());
        assert!(w.check_action(who(4), Place, inside).is_err());
        assert!(w.check_action(who(3), ModifyObjects, inside).is_err());
        assert!(w.check_action(who(2), Place, inside).is_ok());
        // Whoever is banned from the world stays out.
        w.update_access(|list| list.set(who(1), who(4), crate::permissions::Access::None))
            .unwrap();
        assert!(w.check_action(who(4), Break, inside).is_err());
    }
}
