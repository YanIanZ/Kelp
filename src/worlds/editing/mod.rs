//! World editing for staff tools and scripts. Every operation is one atomic,
//! size-limited [`WorldTransaction`](super::WorldTransaction) that is
//! permission-checked at commit, audited and undoable.
mod shapes;
mod tools;
use super::{Authority, Stamp, Tile, TileChange, World, WorldChange};
use crate::base::{ComfortError, ComfortResult, Ring, TilePos, TileRect};
pub use shapes::Shape;
pub use tools::{count_blocks, Pattern};

/// Optional restrictions on which selected tiles are written.
#[derive(Default)]
pub struct Mask<'a> {
    pub region: Option<TileRect>,
    pub filter: Option<&'a dyn Fn(Tile) -> bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditRecord {
    pub at: u64,
    pub authority: Authority,
    pub operation: &'static str,
    pub tiles: usize,
    pub revision: u64,
}

/// Editing session for one world and one authority.
pub struct Editor {
    authority: Authority,
    limit: usize,
    undo: Ring<(&'static str, Vec<TileChange>)>,
    redo: Vec<(&'static str, Vec<TileChange>)>,
    audit: Ring<EditRecord>,
}

impl Editor {
    /// `limit` bounds the tiles changed by one operation.
    pub fn new(authority: Authority, limit: usize) -> Self {
        Self {
            authority,
            limit,
            undo: Ring::new(32),
            redo: Vec::new(),
            audit: Ring::new(256),
        }
    }
    pub fn audit(&self) -> &Ring<EditRecord> {
        &self.audit
    }

    fn stage(
        &self,
        world: &World,
        tiles: impl IntoIterator<Item = (TilePos, Tile)>,
        mask: &Mask,
    ) -> ComfortResult<super::WorldTransaction> {
        let mut tx = world.begin(self.limit);
        for (p, tile) in tiles {
            let Some(old) = world.tile(p) else { continue };
            if mask.region.is_none_or(|r| r.contains(p)) && mask.filter.is_none_or(|f| f(old)) {
                tx.set(world, p, tile)?;
            }
        }
        Ok(tx)
    }
    /// What [`Self::apply`] would change. Tiles outside the world are skipped.
    pub fn preview(
        &self,
        world: &World,
        tiles: impl IntoIterator<Item = (TilePos, Tile)>,
        mask: &Mask,
    ) -> ComfortResult<Vec<TileChange>> {
        world.preview(&self.stage(world, tiles, mask)?, self.authority)
    }
    /// Writes arbitrary tiles as one operation.
    pub fn apply(
        &mut self,
        world: &mut World,
        operation: &'static str,
        tiles: impl IntoIterator<Item = (TilePos, Tile)>,
        mask: &Mask,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        let tx = self.stage(world, tiles, mask)?;
        let change = world.commit(tx, self.authority)?;
        if !change.tiles.is_empty() {
            self.undo.push((operation, change.tiles.clone()));
            self.redo.clear();
        }
        self.record(operation, &change, now);
        Ok(change)
    }
    fn record(&mut self, operation: &'static str, change: &WorldChange, at: u64) {
        self.audit.push(EditRecord {
            at,
            authority: self.authority,
            operation,
            tiles: change.tiles.len(),
            revision: change.revision,
        });
    }

    pub fn draw(
        &mut self,
        world: &mut World,
        shape: Shape,
        tile: Tile,
        mask: &Mask,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        // Clipping first keeps a huge shape from doing unbounded work.
        let bounds = world.dimensions().rect();
        let tiles: Vec<_> = shape.tiles(bounds).map(|p| (p, tile)).collect();
        self.apply(world, "draw", tiles, mask, now)
    }
    pub fn clear(
        &mut self,
        world: &mut World,
        rect: TileRect,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        self.draw(
            world,
            Shape::Rectangle { rect, filled: true },
            Tile::AIR,
            &Mask::default(),
            now,
        )
    }
    /// Replaces foreground blocks, keeping backgrounds.
    pub fn replace(
        &mut self,
        world: &mut World,
        rect: TileRect,
        from: crate::base::TileId,
        to: Tile,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        let tiles: Vec<_> = world
            .grid()
            .region(rect)
            .filter(|(_, t)| t.fg == from)
            .map(|(p, t)| (p, to.with_bg(t.bg)))
            .collect();
        self.apply(world, "replace", tiles, &Mask::default(), now)
    }
    /// Fills the connected area with the same foreground as `start`.
    pub fn flood_fill(
        &mut self,
        world: &mut World,
        start: TilePos,
        tile: Tile,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        let target = world
            .tile(start)
            .ok_or_else(|| ComfortError::validation("tile outside the world"))?
            .fg;
        let area = world.grid().flood(start, self.limit, |t| t.fg == target)?;
        self.apply(
            world,
            "flood",
            area.into_iter().map(|p| (p, tile)),
            &Mask::default(),
            now,
        )
    }
    pub fn paste(
        &mut self,
        world: &mut World,
        stamp: &Stamp,
        at: TilePos,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        self.apply(world, "paste", stamp.place(at), &Mask::default(), now)
    }
    /// Restores an area from another version of the same world, for example a
    /// freshly generated one or a snapshot.
    pub fn restore_region(
        &mut self,
        world: &mut World,
        source: &World,
        rect: TileRect,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        if source.dimensions() != world.dimensions() {
            return Err(ComfortError::validation("world sizes differ"));
        }
        self.apply(
            world,
            "restore",
            source.grid().region(rect),
            &Mask::default(),
            now,
        )
    }

    /// Reverts the latest operation. Fails if any of its tiles changed since,
    /// instead of overwriting someone else's work.
    pub fn undo(&mut self, world: &mut World, now: u64) -> ComfortResult<WorldChange> {
        let (operation, tiles) = self
            .undo
            .pop_newest()
            .ok_or_else(|| ComfortError::not_found("nothing to undo"))?;
        match self.replay(world, &tiles, true) {
            Ok(change) => {
                self.record("undo", &change, now);
                self.redo.push((operation, tiles));
                Ok(change)
            }
            Err(e) => {
                self.undo.push((operation, tiles));
                Err(e)
            }
        }
    }
    pub fn redo(&mut self, world: &mut World, now: u64) -> ComfortResult<WorldChange> {
        let (operation, tiles) = self
            .redo
            .pop()
            .ok_or_else(|| ComfortError::not_found("nothing to redo"))?;
        match self.replay(world, &tiles, false) {
            Ok(change) => {
                self.record("redo", &change, now);
                self.undo.push((operation, tiles));
                Ok(change)
            }
            Err(e) => {
                self.redo.push((operation, tiles));
                Err(e)
            }
        }
    }
    fn replay(
        &self,
        world: &mut World,
        tiles: &[TileChange],
        back: bool,
    ) -> ComfortResult<WorldChange> {
        let mut tx = world.begin(tiles.len());
        for c in tiles {
            let (expected, target) = if back {
                (c.after, c.before)
            } else {
                (c.before, c.after)
            };
            if world.tile(c.pos) != Some(expected) {
                return Err(ComfortError::conflict("tiles changed since this operation"));
            }
            tx.set(world, c.pos, target)?;
            if let Some((before, after)) = &c.detail {
                tx.set_detail(world, c.pos, if back { before } else { after }.clone())?;
            }
        }
        world.commit(tx, self.authority)
    }
}
