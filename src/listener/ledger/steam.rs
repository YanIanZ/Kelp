//! What a burst of steam changes, in one entry for all blocks it reaches.
use super::super::steam::{self, Dir, Pipework, Spot, Steam};
use super::cases::gone;
use super::*;

/// Blocks that steam has changed, to be shown once their batch is stored.
pub(in crate::listener) struct Lit {
    pub ticket: u64,
    pub tiles: Vec<(Spot, TileCell, Steam)>,
}

impl Ledger {
    /// Lets steam out of a block. It stays within the area of one lock, or outside of all of
    /// them, so nobody can move the doors of somebody else. Nothing if it reaches no block that
    /// changes.
    pub async fn steam_later(
        &self,
        id: &WorldId,
        (start, way): (Spot, Dir),
        now: u64,
        held: impl Fn(Spot) -> bool,
        below: &mut dyn FnMut(u64) -> u64,
    ) -> ComfortResult<Option<Lit>> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let at = |(x, y): Spot| {
            let p = TilePos::new(i32::try_from(x).ok()?, i32::try_from(y).ok()?);
            world.tile(p).map(|t| (p, t))
        };
        let locks: Vec<_> = world.areas().collect();
        let lock_of = |p: TilePos| {
            let index = world.index(p)?;
            let mut all = locks.iter();
            all.find(|(lock, area)| *lock == p || area.covers(index))
                .map(|l| l.0)
        };
        let home = lock_of(at(start).ok_or_else(gone)?.0);
        let see = |spot| {
            let (p, tile) = at(spot)?;
            // Blocks that were there before steam worked know nothing yet.
            let known = match world.detail(p).and_then(Words::read) {
                Some(Words::Steam(steam)) => steam,
                _ => match super::super::blocks::find(tile.fg.0.into())?.kind {
                    super::super::blocks::Kind::Steam(role) => Steam::new(role),
                    _ => return None,
                },
            };
            (lock_of(p) == home).then_some(Pipework {
                left: super::super::decor::is_left(tile.flags),
                steam: known,
            })
        };
        // Whoever set it off saw the block before it was broken.
        if see(start).is_none_or(|p| p.steam.role.gives() != Some(way)) {
            return Ok(None);
        }
        let changed = steam::burst((start, way), now, see, held, below);
        if changed.is_empty() {
            return Ok(None);
        }
        let mut tx = world.begin(steam::WORK);
        let mut tiles = Vec::new();
        for (spot, pipe) in changed {
            let (p, mut tile) = at(spot).ok_or_else(gone)?;
            let kind = super::super::blocks::Kind::Steam(pipe.steam.role);
            let look = super::super::decor::keeps(tile.flags, kind.flags(pipe.steam.on));
            tile.flags = super::super::decor::looks_left(look, pipe.left);
            tx.set(world, p, tile)?;
            tx.set_detail(world, p, Some(Words::Steam(pipe.steam).detail()))?;
            tiles.push((spot, comfort_world::cell(tile), pipe.steam));
        }
        let edit = world.stage(&tx, Authority::Server)?;
        let nothing = state.economy.containers().begin();
        let prepared = state.economy.prepare_terrain(nothing, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok(Some(Lit { ticket, tiles }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::locks::blank;
    use super::super::super::steam::Role;
    use super::super::tests::{order, who, Dir};
    use super::*;
    use comfort::prelude::{ComfortConfig, ComfortEngine};

    async fn put(ledger: &Ledger, at: Spot, raw: u32, words: Option<Words>) -> ComfortResult<()> {
        let id = WorldId::parse("STEAMY")?;
        let (mut bag, _, _) = ledger.bag(who(1)).await?;
        if let Some(dirt) = bag.iter_mut().find(|(raw, _)| *raw == 2) {
            dirt.1 -= 1;
        }
        let cell = TileCell {
            fg_raw: raw,
            ..TileCell::AIR
        };
        let extra = Extra {
            // The test knows none of these blocks, so dirt pays for them.
            spends: Some(2),
            leaves: Some(Vec::new()),
            words,
            ..Extra::default()
        };
        let moved = ledger.change_later(who(1), &id, at, cell, &bag, extra);
        moved.await.map(|_| ())
    }

    #[tokio::test]
    async fn a_burst_is_one_edit_stays_in_its_area_and_leaves_nothing_behind() -> ComfortResult<()>
    {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse("STEAMY")?;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        ledger.purchase(who(1), order(1, 21, 0, 1)).await?;
        let known = |role| Some(Words::Steam(Steam::new(role)));
        let (from, tube, door) = ((3, 3), (3, 4), (4, 4));
        put(&ledger, from, 3270, known(Role::Stomper)).await?;
        put(&ledger, tube, 3260, known(Role::Tube)).await?;
        put(&ledger, door, 3286, known(Role::Door)).await?;
        let pulse = async |held: bool| {
            let below = &mut |_| 0;
            let burst = ledger.steam_later(&id, (from, steam::Dir::Down), 7, |_| held, below);
            burst.await.map(|lit| lit.map(|l| l.tiles))
        };
        let is_open = async || match ledger.words(&id, door).await {
            Some(Words::Steam(steam)) => steam.on,
            _ => panic!("no door"),
        };
        let lit = pulse(false).await?.expect("a door that opens");
        assert_eq!((lit.len(), lit[0].0), (1, door));
        assert!(!lit[0].1.is_solid() && is_open().await);
        // It does not close on somebody.
        assert!(pulse(true).await?.is_none() && is_open().await);
        assert!(pulse(false).await?.unwrap()[0].1.is_solid());
        assert!(pulse(false).await?.is_some() && is_open().await);
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);

        let ledger = dir.open_with(Options::default()).await;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        let pulse = async || {
            let below = &mut |_| 0;
            let burst = ledger.steam_later(&id, (from, steam::Dir::Down), 7, |_| false, below);
            burst.await.map(|lit| lit.map(|l| l.tiles.len()))
        };
        let Some(Words::Steam(kept)) = ledger.words(&id, door).await else {
            panic!("no door after a crash");
        };
        assert!(kept.on && !ledger.tile(&id, door).await.unwrap().is_solid());
        // Steam does not go into the area of a lock from outside.
        let lock = Words::Lock(blank(202, who(1), "Alpha"));
        put(&ledger, (5, 4), 202, Some(lock)).await?;
        assert!(ledger.fence(&id, door).await.is_some() && ledger.fence(&id, from).await.is_none());
        assert_eq!(pulse().await?, None);
        put(&ledger, (5, 4), 0, None).await?;
        assert_eq!(pulse().await?, Some(1));
        // A broken tube leaves no state, and nothing goes on behind it.
        put(&ledger, tube, 0, None).await?;
        assert!(ledger.words(&id, tube).await.is_none());
        assert_eq!(pulse().await?, None);
        // Nor does a source that is gone give any.
        put(&ledger, tube, 3260, known(Role::Tube)).await?;
        put(&ledger, from, 0, None).await?;
        assert!(pulse().await?.is_none(), "steam from nothing");
        assert!(ledger.store_edits().await.is_empty());
        Ok(())
    }
}
