//! Changes of locks. The tiles of one are chosen here, so nobody can ask for others.
use super::super::locks::{size, Act};
use super::cases::{gone, At};
use super::*;
use crate::worlds::Area;

/// A changed lock, to be told once its batch is stored.
pub(in crate::listener) struct Locked {
    pub cell: TileCell,
    pub ticket: u64,
    pub area: Area,
    /// Tiles that it had until now.
    pub released: Vec<(u32, u32)>,
}
/// A lock in a world with its number and tiles.
pub(in crate::listener) type Fenced = ((u32, u32), u16, Vec<(u32, u32)>);

fn place(p: TilePos) -> (u32, u32) {
    (p.x as u32, p.y as u32)
}

impl Ledger {
    /// Whether somebody may place a lock here. In a world with an owner that takes the right to
    /// manage locks.
    pub async fn may_lock(
        &self,
        account: AccountId,
        id: &WorldId,
        (x, y): (u32, u32),
    ) -> ComfortResult<()> {
        let state = self.state.lock().await;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        Self::lockable(world, account, p)
    }
    pub(super) fn lockable(world: &World, account: AccountId, p: TilePos) -> ComfortResult<()> {
        let owned = world.access().owner().is_some();
        if owned
            && world
                .check_action(account, WorldAction::ManageLocks, None)
                .is_err()
        {
            let text = "You must be world owner to place locks!";
            return Err(ComfortError::forbidden(text));
        }
        match world.area_at(p) {
            Some(_) => Err(ComfortError::conflict("This spot is locked already.")),
            None => Ok(()),
        }
    }
    /// All locks of a world.
    pub async fn fences(&self, id: &WorldId) -> Vec<Fenced> {
        let state = self.state.lock().await;
        let Some(world) = state.worlds.get(id).map(|live| &live.world) else {
            return Vec::new();
        };
        let tiles = |area: &Area| {
            area.tiles
                .iter()
                .map(|t| place(world.position(*t)))
                .collect()
        };
        let all = world.areas();
        all.filter_map(|(p, area)| Some((place(p), world.index(p)?, tiles(area))))
            .collect()
    }
    /// The number of the lock that a tile is under. Its own tile is not.
    pub async fn fence(&self, id: &WorldId, (x, y): (u32, u32)) -> Option<u16> {
        let state = self.state.lock().await;
        let world = &state.worlds.get(id)?.world;
        let p = TilePos::new(x.try_into().ok()?, y.try_into().ok()?);
        let (lock, _) = world.area_at(p).filter(|(lock, _)| *lock != p)?;
        world.index(lock)
    }

    /// Locks with members whose time is over, and the owner of each.
    pub async fn outdated(&self, now: u64) -> Vec<(WorldId, At, AccountId)> {
        let state = self.state.lock().await;
        let mut out = Vec::new();
        for (id, live) in &state.worlds {
            for (p, area) in live.world.areas() {
                let tile = live
                    .world
                    .tile(p)
                    .filter(|_| area.over(now).next().is_some());
                out.extend(tile.map(|t| (id.clone(), (place(p), u32::from(t.fg.0)), area.owner)));
            }
        }
        out
    }

    /// Does something with a lock, or nothing if that changes nothing.
    pub async fn lock_later(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), raw): At,
        act: &Act,
    ) -> ComfortResult<Option<Locked>> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let tile = world.tile(p).filter(|t| u32::from(t.fg.0) == raw);
        let tile = tile.ok_or_else(gone)?;
        let Some(Words::Lock(old)) = world.detail(p).and_then(Words::read) else {
            return Err(gone());
        };
        let mut new = old.clone();
        if *act == Act::Leave {
            // Leaving needs no other right than the one that is given up.
            new.remove(account);
        } else if !matches!(act, Act::End(_)) {
            // Asked again, because the page may be older than a change of rights.
            world.manages(account, &old)?;
        }
        match act {
            Act::Set {
                open,
                skips_air,
                only,
                limits_members,
                again,
            } => {
                new.open = *open;
                new.skips_air = *skips_air;
                new.only = *only;
                new.limits_members = *limits_members;
                if *again {
                    new.tiles = world.reach(p, size(raw), new.skips_air)?;
                }
            }
            Act::Add(who, name, end) => {
                if *who == new.owner || new.members.contains_key(who) {
                    return Err(ComfortError::conflict("They already have access."));
                }
                if new.members.len() >= Area::MAX_MEMBERS {
                    return Err(ComfortError::conflict("Lock has reached access limit!"));
                }
                new.members.insert(*who, name.clone());
                new.until.extend(end.map(|end| (*who, end)));
            }
            Act::Remove(who) => {
                new.remove(*who);
            }
            Act::End(now) => old.over(*now).for_each(|who| new.remove(who)),
            Act::Leave => {}
        }
        if new == old {
            return Ok(None);
        }
        let released = old.tiles.iter().filter(|t| !new.covers(**t));
        let released = released.map(|t| place(world.position(*t))).collect();
        let words = Words::Lock(new.clone());
        let (cell, ticket) = self.keep(state, id, (p, tile), (&words, &[]))?;
        Ok(Some(Locked {
            cell,
            ticket,
            area: new,
            released,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::locks::blank;
    use super::super::tests::{order, who, Dir};
    use super::*;
    use comfort::prelude::{ComfortConfig, ComfortEngine};

    const SPOT: (u32, u32) = (3, 3);
    const LOCK: u32 = 202;

    async fn change(
        ledger: &Ledger,
        (account, at): (u64, (u32, u32)),
        raw: u32,
        words: Option<Words>,
    ) -> ComfortResult<Option<Area>> {
        let id = WorldId::parse("FENCED")?;
        let (mut bag, _, _) = ledger.bag(who(account)).await?;
        if let Some(dirt) = bag.iter_mut().find(|(raw, _)| *raw == 2) {
            dirt.1 -= 1;
        }
        let cell = TileCell {
            fg_raw: raw,
            ..TileCell::AIR
        };
        let extra = Extra {
            // The test knows no locks, so dirt pays for one.
            spends: Some(2),
            words,
            ..Extra::default()
        };
        let moved = ledger.change_later(who(account), &id, at, cell, &bag, extra);
        Ok(moved.await?.area)
    }

    #[tokio::test]
    async fn a_lock_its_members_and_tiles_survive_a_crash() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse("FENCED")?;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        for account in [1, 2, 3] {
            ledger.purchase(who(account), order(1, 21, 0, 1)).await?;
        }
        let lock = |by, name| Some(Words::Lock(blank(LOCK, who(by), name)));
        // Only somebody who may manage locks places one.
        let stranger = change(&ledger, (2, SPOT), LOCK, lock(2, "Bravo")).await;
        assert_eq!(
            stranger.unwrap_err().kind(),
            crate::base::ErrorKind::Forbidden
        );
        let area = change(&ledger, (1, SPOT), LOCK, lock(1, "Alpha")).await?;
        let area = area.expect("tiles");
        assert_eq!(area.tiles.len(), 10);
        let again = change(&ledger, (1, (4, 3)), LOCK, lock(1, "Alpha")).await;
        assert!(again.unwrap_err().message().contains("locked already"));

        let at = (SPOT, LOCK);
        let add = Act::Add(who(2), "Bravo".into(), None);
        let theirs = ledger.lock_later(who(2), &id, at, &add).await;
        assert!(theirs.is_err(), "somebody who adds themselves");
        ledger
            .lock_later(who(1), &id, at, &add)
            .await?
            .expect("a change");
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);

        let ledger = dir.open_with(Options::default()).await;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        let Some(Words::Lock(kept)) = ledger.words(&id, SPOT).await else {
            panic!("no lock");
        };
        assert_eq!((&kept.tiles, kept.members.len()), (&area.tiles, 1));
        let fences = ledger.fences(&id).await;
        assert_eq!(
            (fences.len(), fences[0].0, fences[0].2.len()),
            (1, SPOT, 10)
        );
        assert_eq!(ledger.fence(&id, (4, 3)).await, Some(fences[0].1));
        assert_eq!(ledger.fence(&id, SPOT).await, None);
        // The member builds, the other one does not, and neither breaks the lock.
        assert!(change(&ledger, (3, (4, 3)), 2, None).await.is_err());
        change(&ledger, (2, (4, 3)), 2, None).await?;
        let may = |n| ledger.may(who(n), &id, WorldAction::Break, SPOT);
        assert!(may(1).await.is_ok() && may(2).await.is_err());
        // Leaving works once and only for oneself.
        let left = ledger.lock_later(who(2), &id, at, &Act::Leave).await?;
        assert!(left.unwrap().area.members.is_empty());
        assert!(ledger
            .lock_later(who(2), &id, at, &Act::Leave)
            .await?
            .is_none());
        // Access with an end lasts until then, also over a restart, and ends once.
        let add = Act::Add(who(2), "Bravo".into(), Some(5_000));
        ledger
            .lock_later(who(1), &id, at, &add)
            .await?
            .expect("a change");
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);
        let ledger = dir.open_with(Options::default()).await;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        let may = || ledger.may(who(2), &id, WorldAction::Place, (4, 3));
        assert!(may().await.is_ok() && ledger.outdated(4_999).await.is_empty());
        let over = ledger.outdated(5_000).await;
        assert_eq!(over, [(id.clone(), at, who(1))]);
        let end = Act::End(5_000);
        let ended = ledger.lock_later(who(1), &id, at, &end).await?.unwrap();
        assert!(ended.area.members.is_empty() && ended.area.until.is_empty());
        assert!(may().await.is_err() && ledger.outdated(9_000).await.is_empty());
        assert!(ledger.lock_later(who(1), &id, at, &end).await?.is_none());
        // Somebody who may not manage the lock any more cannot use a page from before.
        let again = Act::Add(who(3), "Charlie".into(), None);
        assert!(ledger.lock_later(who(2), &id, at, &again).await.is_err());
        Ok(())
    }
}
