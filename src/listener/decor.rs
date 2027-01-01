//! Tools for a tile that change how it looks and not what it is: paint, glue, a spatula that
//! turns blocks around, fire and water. The look is in spare bits of the tile, so it goes with the
//! block. Sprays make trees older.
use super::ledger::Plant;
use super::*;
use crate::logon;
use crate::permissions::WorldAction;
use crate::text::format::duration;

/// Bits of a tile beyond those of Comfort and of `worlds::flags`.
const RED: u16 = 1 << 8;
const GREEN: u16 = 1 << 9;
const BLUE: u16 = 1 << 10;
const FLIPPED: u16 = 1 << 11;
const GLUED: u16 = 1 << 12;
const BURNS: u16 = 1 << 13;
const WET: u16 = 1 << 14;
/// Part of the world since it was made. Nobody sees it, and it goes with the block.
const MADE: u16 = 1 << 15;
pub(super) const NATURAL: TileFlags = TileFlags(MADE);
const PAINT: u16 = RED | GREEN | BLUE;
const ALL: u16 = PAINT | FLIPPED | GLUED | BURNS | WET | MADE;

/// The same for clients.
const DRAWN: [(u16, u32); 7] = [
    (RED, 0x2000_0000),
    (GREEN, 0x4000_0000),
    (BLUE, 0x8000_0000),
    (FLIPPED, 0x0020_0000),
    (GLUED, 0x0800_0000),
    (BURNS, 0x1000_0000),
    (WET, 0x0400_0000),
];

pub(super) const BRUSH: u16 = 3494;
pub(super) const BRUSH_PRICE: u16 = 100;
const VARNISH: u16 = 3492;
const GLUE: u16 = 1866;
const SPATULA: u16 = 2966;
const LIGHTER: u16 = 3062;
const WATER: u16 = 822;
#[rustfmt::skip]
const PAINTS: [(u16, u16); 8] = [
    (3478, RED), (3480, RED | GREEN), (3482, GREEN), (3484, GREEN | BLUE), (3486, BLUE),
    (3488, RED | BLUE), (3490, PAINT), (VARNISH, 0),
];
/// Hours by which a tree gets older.
const SPRAYS: [(u16, u64); 4] = [(228, 1), (1778, 24), (5764, 72), (1062, 720)];

/// What the store sells, and for how many gems a pack.
#[rustfmt::skip]
pub(super) const SHELF: [(u16, u16); 12] = [
    (3478, 25), (3480, 25), (3482, 25), (3484, 25), (3486, 25), (3488, 25), (3490, 25),
    (VARNISH, 15), (GLUE, 25), (SPATULA, 25), (LIGHTER, 40), (228, 40),
];
/// Sold one at a time.
pub(super) const STRONG: [(u16, u16); 3] = [(1778, 150), (5764, 400), (1062, 2500)];

/// Tiles that burn in one world.
const FIRES: usize = 150;

pub(super) fn goods() -> impl Iterator<Item = u16> {
    SHELF.iter().chain(&STRONG).map(|s| s.0)
}
/// Whether something can be done with it on this block.
pub(super) fn is_tool(raw: u32) -> bool {
    raw == u32::from(WATER) || goods().any(|g| u32::from(g) == raw)
}

/// What clients draw besides the block itself.
pub(crate) fn drawn(flags: TileFlags) -> u32 {
    let on = DRAWN.iter().filter(|d| flags.0 & d.0 != 0);
    on.fold(0, |all, d| all | d.1)
}
/// Other flags with the look that a tile has already.
pub(super) fn keeps(old: TileFlags, new: TileFlags) -> TileFlags {
    TileFlags(new.0 | old.0 & ALL)
}
pub(super) fn is_left(flags: TileFlags) -> bool {
    flags.0 & FLIPPED != 0
}
pub(super) fn looks_left(flags: TileFlags, left: bool) -> TileFlags {
    match left {
        true => TileFlags(flags.0 | FLIPPED),
        false => TileFlags(flags.0 & !FLIPPED),
    }
}
/// A block that looks to the left, if it has two sides.
pub(super) fn facing(cell: TileCell, left: bool) -> TileCell {
    let flags = match left && blocks::flips(cell.fg_raw) {
        true => TileFlags(cell.flags.0 | FLIPPED),
        false => cell.flags,
    };
    TileCell { flags, ..cell }
}

/// The new flags of a tile, or why the tool does nothing there.
fn after(
    tool: u16,
    tile: TileCell,
    brush: bool,
    fires: usize,
) -> std::result::Result<TileFlags, String> {
    let flags = tile.flags.0;
    let kind = blocks::find(tile.fg_raw).map(|b| b.kind);
    let empty = tile.fg_raw == 0 && tile.bg_raw == 0;
    let new = match tool {
        GLUE if empty => return Err("There's nothing to glue!".into()),
        GLUE => flags ^ GLUED,
        SPATULA if !blocks::flips(tile.fg_raw) => {
            return Err("Block does not have both sides!".into())
        }
        SPATULA => flags ^ FLIPPED,
        LIGHTER if empty => return Err("There's nothing to burn!".into()),
        LIGHTER if flags & BURNS != 0 => return Err("That burns already!".into()),
        LIGHTER if fires >= FIRES => return Err("There is enough fire in this world!".into()),
        LIGHTER => flags | BURNS,
        WATER if flags & BURNS != 0 => flags & !BURNS,
        // It fills an empty place, or is taken out again.
        WATER if tile.fg_raw != 0 => return Err("There's no fire here.".into()),
        WATER => flags ^ WET,
        _ => {
            let paint = PAINTS.iter().find(|p| p.0 == tool);
            let paint = paint.ok_or("That does nothing here.")?.1;
            if !brush {
                return Err("You need a Paintbrush in your hand to apply paint!".into());
            }
            if empty {
                return Err("There's nothing to paint!".into());
            }
            if kind == Some(blocks::Kind::Lock) {
                return Err("That's too special to paint.".into());
            }
            match (flags & PAINT == paint, paint) {
                (true, 0) => return Err("Don't waste your varnish on an unpainted block!".into()),
                (true, _) => return Err("That block is already painted that color!".into()),
                _ => flags & !PAINT | paint,
            }
        }
    };
    Ok(TileFlags(new))
}

impl Connections {
    /// Uses a tool on a tile. The answer comes once it is stored.
    pub(super) async fn decorate(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        tool: u16,
        place: (u32, u32),
    ) -> ComfortResult<()> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        if self.deal_of(account).is_some() {
            return refuse("Finish your trade first.");
        }
        let missing = || ComfortError::not_found("player");
        let (_, world) = self.here(state, slot).ok_or_else(missing)?;
        let map = state.worlds.get(&world).ok_or_else(missing)?;
        let (x, y) = place;
        let tile = map.get_tile(x, y).ok_or_else(missing)?;
        if tile.flags.contains(TileFlags::PROTECTED) || tile.fg_raw == terrain::EXIT {
            return refuse("That is too special.");
        }
        let now = ledger::now_ms();
        let spray = SPRAYS.iter().find(|s| s.0 == tool);
        let (change, told) = if let Some((_, hours)) = spray {
            let tree = self.farm.is_seed(tile.fg_raw);
            let plant = match tree {
                true => self.ledger.plant(&world, place).await,
                false => None,
            };
            let Some((seed, plant)) = plant else {
                return refuse("Use this on a growing tree to speed its growth.");
            };
            if self.farm.left(seed, plant, now) == 0 {
                let why = "This tree has already bloomed, don't waste your spray on it!";
                return refuse(why);
            }
            let ms = hours * 3_600_000;
            let plant = Plant {
                at: plant.at.saturating_sub(ms),
                ..plant
            };
            let name = blocks::name(seed - 1).unwrap_or("The".into());
            let told = match self.farm.left(seed, plant, now) {
                0 => format!("{name} Tree grew to full size!"),
                _ => format!("{name} Tree aged {}.", duration(ms)),
            };
            (ledger::Touch::Grows(seed, plant), told)
        } else {
            self.ledger
                .may(account, &world, WorldAction::ModifyObjects, place)
                .await?;
            let brush = self.worn[slot].contains(&BRUSH);
            let fires = match tool {
                LIGHTER => self.ledger.fires(&world).await,
                _ => 0,
            };
            match after(tool, tile, brush, fires) {
                Ok(flags) => (ledger::Touch::Looks(flags), String::new()),
                Err(why) => return refuse(&why),
            }
        };
        // Whoever takes water out has it in the bucket.
        let spends = Some(tool).filter(|t| *t != WATER || !is_wet(tile.flags));
        let touched = self
            .ledger
            .touch_later(account, &world, (place, tile), spends, change)
            .await?;
        let (ticket, cell) = touched;
        self.sync(state, account).await?;
        let map = state.worlds.get_mut(&world).ok_or_else(missing)?;
        map.set_tile(x, y, cell)?;
        let (ledger, farm) = (&self.ledger, &self.farm);
        let there = tools::attached(ledger, farm, &world, cell.fg_raw, place, now).await;
        let mut changes = vec![tools::Change::Tile {
            world: world.clone(),
            place,
            frame: tools::tile_frame(x, y, cell, there.as_ref()),
            experience: u64::from(tool == WATER && burns(tile.flags)),
            seen: Vec::new(),
        }];
        if !told.is_empty() {
            changes.push(tools::Change::Answer(told));
        }
        let effect = match tool {
            WATER => Some(34),
            _ if PAINTS.iter().any(|p| p.0 == tool) => Some(168),
            SPATULA => Some(97),
            _ => None,
        };
        if let Some(effect) = effect {
            let frame = logon::particle(effect, x as f32 + 0.5, y as f32 + 0.5);
            changes.push(tools::Change::Frame { world, frame });
        }
        for change in changes {
            self.unconfirmed.push(tools::Unconfirmed {
                ticket,
                account,
                change,
            });
        }
        Ok(())
    }
}

/// Whether a tile has water in it, and only that part of its look.
pub(super) fn is_wet(flags: TileFlags) -> bool {
    flags.0 & WET != 0
}
pub(super) const fn wet() -> TileFlags {
    TileFlags(WET)
}
pub(super) fn water(flags: TileFlags) -> TileFlags {
    TileFlags(flags.0 & WET)
}
/// Whether a tile burns.
pub(super) fn burns(flags: TileFlags) -> bool {
    flags.0 & BURNS != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(fg_raw: u32, bits: u16) -> TileCell {
        TileCell {
            fg_raw,
            flags: TileFlags(TileFlags::SOLID.0 | bits),
            ..TileCell::AIR
        }
    }
    fn look(tool: u16, cell: TileCell) -> std::result::Result<u16, String> {
        let flags = after(tool, cell, true, 0)?;
        assert!(flags.contains(TileFlags::SOLID), "what it is stays");
        Ok(flags.0 & ALL)
    }

    #[test]
    fn paint_replaces_paint_and_nothing_else() {
        let dirt = |bits| tile(2, bits);
        assert_eq!(look(3478, dirt(0)), Ok(RED));
        assert_eq!(look(3484, dirt(RED | GLUED)), Ok(GREEN | BLUE | GLUED));
        assert_eq!(look(3490, dirt(RED)), Ok(PAINT));
        assert!(look(3478, dirt(RED)).unwrap_err().contains("already"));
        assert_eq!(look(VARNISH, dirt(PAINT | BURNS)), Ok(BURNS));
        assert!(look(VARNISH, dirt(0)).unwrap_err().contains("waste"));
        assert!(look(3478, TileCell::AIR).is_err());
        assert!(after(3478, dirt(0), false, 0).is_err(), "without a brush");
        // Every color is another one.
        let mut colors: Vec<_> = PAINTS.iter().map(|p| p.1).collect();
        colors.sort_unstable();
        colors.dedup();
        assert_eq!(colors.len(), PAINTS.len());
    }

    #[test]
    fn glue_fire_and_water_come_and_go() {
        assert_eq!(look(GLUE, tile(2, 0)), Ok(GLUED));
        assert_eq!(look(GLUE, tile(2, GLUED | RED)), Ok(RED));
        assert_eq!(look(LIGHTER, tile(2, 0)), Ok(BURNS));
        assert!(look(LIGHTER, tile(2, BURNS)).is_err());
        assert!(after(LIGHTER, tile(2, 0), false, FIRES).is_err());
        assert_eq!(look(WATER, tile(2, BURNS | BLUE)), Ok(BLUE));
        assert!(look(WATER, tile(2, 0)).is_err());
        assert_eq!(after(WATER, TileCell::AIR, false, 0), Ok(TileFlags(WET)));
        let wet = TileCell {
            flags: TileFlags(WET),
            ..TileCell::AIR
        };
        assert_eq!(after(WATER, wet, false, 0), Ok(TileFlags::NONE));
        assert_eq!(water(TileFlags(WET | RED | 1)), TileFlags(WET));
        // Without an item file nothing is known to have two sides.
        assert!(look(SPATULA, tile(2, 0)).is_err());
        assert_eq!(facing(tile(2, 0), true), tile(2, 0));
    }

    #[test]
    fn clients_get_bits_of_their_own_and_switches_keep_the_look() {
        assert_eq!(drawn(TileFlags(0xff)), 0);
        let all = drawn(TileFlags(ALL));
        assert_eq!(all.count_ones(), 7);
        // None of them announces bytes behind the tile, or a switch that is on.
        assert_eq!(all & 0x00df_ffff, 0);
        let on = keeps(TileFlags(RED | 1), TileFlags::NONE);
        assert_eq!(on, TileFlags(RED));
        assert!(goods().all(|raw| is_tool(raw.into())));
        for (raw, _) in PAINTS.iter().chain(&SHELF) {
            assert!(!effects::usable((*raw).into()));
        }
    }
}
