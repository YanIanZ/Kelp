//! Terrain of new worlds. With the blocks of an item file it is the [`cove`], otherwise the
//! layout of Wureta: level ground at half height, single rocks in the soil, lava just above a
//! floor of bedrock. `KELP_QA_TERRAIN=features` adds dungeons and islands to the latter.
use super::cove;
#[cfg(test)]
use super::terrain;
use crate::base::{ComfortResult, Dimensions, Seed, TileId, TilePos};
#[cfg(test)]
use crate::integrations::comfort_world;
use crate::worlds::generation::{
    DungeonConfig, GenerationConfig, GenerationContext, GenerationStage, Palette, SkyIslandConfig,
    TerrainPreset, WorldGenerator,
};
use crate::worlds::{Tile, World};
use comfort::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Level,
    Features,
    Cove,
}
impl Shape {
    /// `blocks` is whether players can break and place more than soil and rock.
    pub fn of(features: bool, blocks: bool, (width, height): (u32, u32)) -> Self {
        if features {
            Self::Features
        } else if blocks && cove::fits(width, height) && cove::is_known() {
            Self::Cove
        } else {
            Self::Level
        }
    }
}

const LAVA: TileId = TileId(4);
/// Rows of bedrock, and rows with lava above them.
const BEDROCK: u8 = 6;
const HOT: i32 = 4;

/// Restricts the generator to tiles that the live server and its clients know.
fn config(dimensions: Dimensions, features: bool) -> GenerationConfig {
    let mut config = GenerationConfig::preset(TerrainPreset::Flat, dimensions);
    let known = Palette::development();
    let (soil, rock) = (known.soil, known.rock);
    config.palette = Palette {
        grass: soil,
        sand: soil,
        snow: soil,
        mud: soil,
        ash: rock,
        trunk: rock,
        leaves: soil,
        shrub: soil,
        flowers: vec![soil],
        cactus: soil,
        boulder: rock,
        ..known
    };
    config.ores.clear();
    config.vegetation = None;
    // Comfort has no liquids. Lava is a solid tile here.
    config.liquids = None;
    // As before, only the exit and the block below it are protected.
    config.spawn.protection = 0;
    config.caves = None;
    config.terrain.bedrock_rows = BEDROCK;
    if features {
        // Only shapes of the tiles above, because clients know no others.
        config.features.dungeon = Some(DungeonConfig {
            rooms: 5,
            // Rock is drawn as one boulder per tile and looks piled up in rows.
            wall: soil,
            background: config.palette.cave_wall,
            centerpiece: None,
            min_depth: 8,
            protected: false,
        });
        config.features.sky_islands = Some(SkyIslandConfig {
            rate: 2,
            width: (6, 11),
            clearance: 10,
        });
    }
    config
}

/// What lies in the soil. The shares are those of Wureta.
struct Ground;
impl GenerationStage for Ground {
    fn name(&self) -> &'static str {
        "live-ground"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let palette = &ctx.config.palette;
        let (soil, rock, wall) = (palette.soil, palette.rock, palette.cave_wall);
        let mut rng = ctx.rng("live-ground");
        for y in 0..ctx.height() {
            for x in 0..ctx.width() {
                let top = ctx.surface[x as usize];
                let p = TilePos::new(x, y);
                let old = ctx.get(p);
                // Rooms and islands of `features` keep their shape.
                if y < top || !old.is_solid() || ctx.is_reserved(p) {
                    continue;
                }
                let tile = if y >= ctx.floor() {
                    old.fg
                } else if y >= ctx.floor() - HOT {
                    match rng.below(76) {
                        0..=4 => rock,
                        5..=20 => LAVA,
                        _ => soil,
                    }
                } else if y >= top + 2 && rng.below(51) <= 1 {
                    rock
                } else {
                    soil
                };
                ctx.put(p, Tile::solid(tile).with_bg(wall));
            }
        }
        Ok(())
    }
}

/// A bedrock block below the entrance and open sky above it.
struct Entrance;
impl GenerationStage for Entrance {
    fn name(&self) -> &'static str {
        "live-entrance"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let (width, center) = (ctx.width(), ctx.width() / 2);
        // Players arrive on the highest block of the entrance column. An island
        // above the door would strand them.
        let islands = ctx.config.features.sky_islands.is_some();
        let near = (center - 6).max(0)..(center + 7).min(width);
        for x in near.filter(|_| islands) {
            for y in 0..ctx.surface[x as usize] {
                let p = TilePos::new(x, y);
                if ctx.grid.get(p).is_some_and(|t| !t.is_open()) {
                    ctx.put(p, Tile::AIR);
                }
            }
        }
        let bedrock = Tile::solid(ctx.config.palette.bedrock);
        let wall = ctx.config.palette.cave_wall;
        let below = TilePos::new(center, ctx.surface[center as usize]);
        ctx.put(below, bedrock.with_bg(wall));
        Ok(())
    }
}

/// The world every server generates for this name.
pub(super) fn make(id: &WorldId, width: u32, height: u32, shape: Shape) -> ComfortResult<World> {
    let side = |tiles: u32| {
        u16::try_from(tiles).map_err(|_| ComfortError::validation("unsupported terrain geometry"))
    };
    let size = Dimensions::new(side(width)?, side(height)?)?;
    let maker = WorldGenerator::new()
        .world(id.as_str())
        // The same name always gives the same world, also after a restart.
        .seed(Seed::from_name(id.as_str()).0)
        .config(config(size, shape == Shape::Features));
    let maker = match shape {
        Shape::Cove => maker.stage(cove::Cove),
        _ => maker.stage(Ground),
    };
    let mut world = maker.stage(Entrance).generate()?.world;
    if shape == Shape::Cove {
        cove::finish(&mut world)?;
    }
    Ok(world)
}

#[cfg(test)]
fn populate(state: &mut EngineState, id: &WorldId, features: bool) -> ComfortResult<()> {
    let target = state.try_ensure_world(id.clone())?;
    let shape = Shape::of(features, false, (0, 0));
    let world = make(id, target.width_tiles(), target.height_tiles(), shape)?;
    comfort_world::publish(&world, state)
}

/// Generates a world in the engine only, for tests of what happens in one.
#[cfg(test)]
pub(super) fn landing(
    state: &mut EngineState,
    id: &WorldId,
    features: bool,
) -> ComfortResult<Option<(f32, f32)>> {
    if !state.worlds.contains_key(id) {
        if let Err(error) = populate(state, id, features) {
            state.worlds.remove(id);
            return Err(error);
        }
    }
    terrain::safe_position(state, id, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(state: &EngineState, id: &WorldId) -> Vec<TileCell> {
        let w = &state.worlds[id];
        (0..w.height_tiles())
            .flat_map(|y| (0..w.width_tiles()).map(move |x| w.get_tile(x, y).unwrap()))
            .collect()
    }

    #[tokio::test]
    async fn worlds_use_known_tiles_and_a_usable_entrance() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        for n in 0..300 {
            let features = n % 2 == 1;
            let id = WorldId::parse(format!("COVE{n}"))?;
            let (x, y) = landing(state, &id, features)?.expect("landing");
            let w = &state.worlds[&id];
            let (cx, floor) = (w.width_tiles() / 2, (y + terrain::HEIGHT).round() as u32);
            assert_eq!(x as u32, cx, "{id}");
            let exit = w.get_tile(cx, floor - 1).unwrap();
            assert_eq!(exit.fg_raw, terrain::EXIT);
            assert!(exit.flags.contains(TileFlags::INTERACTABLE));
            let pedestal = w.get_tile(cx, floor).unwrap();
            assert_eq!(pedestal.fg_raw, 8);
            assert!(pedestal.flags.contains(TileFlags::PROTECTED));
            // Players can dig next to the entrance.
            let beside = w.get_tile(cx + 2, floor).unwrap();
            assert_eq!(beside.fg_raw, 2, "{id}");
            assert!(!beside.flags.contains(TileFlags::PROTECTED));
            let all = cells(state, &id);
            assert!(all.iter().any(|t| t.fg_raw == 4));
            assert!(all
                .iter()
                .all(|t| matches!(t.fg_raw, 0 | 2 | 4 | 6 | 8 | 10)
                    && matches!(t.bg_raw, 0 | 14)
                    && t.is_solid() != matches!(t.fg_raw, 0 | 6)));
            state.worlds.remove(&id);
        }
        Ok(())
    }

    #[test]
    fn worlds_have_the_layout_of_wureta() -> ComfortResult<()> {
        let mut total = [0usize; 3];
        for n in 0..100 {
            let world = make(&WorldId::parse(format!("FLAT{n}"))?, 128, 64, Shape::Level)?;
            for y in 0..64 {
                for x in 0..128 {
                    let tile = world.grid().get(TilePos::new(x, y)).unwrap();
                    let allowed: &[u16] = match y {
                        0..=30 => &[0],
                        31 => &[0, 6],
                        32 => &[2, 8],
                        33 => &[2],
                        34..=53 => &[2, 10],
                        54..=57 => &[2, 4, 10],
                        _ => &[8],
                    };
                    assert!(allowed.contains(&tile.fg.0), "{x},{y}: {tile:?}");
                    assert_eq!(tile.bg.0, if y < 32 { 0 } else { 14 }, "{x},{y}");
                    if (34..=53).contains(&y) {
                        total[0] += usize::from(tile.fg.0 == 10);
                    } else if (54..=57).contains(&y) {
                        total[1] += usize::from(tile.fg.0 == 4);
                        total[2] += usize::from(tile.fg.0 == 10);
                    }
                }
            }
        }
        // 2 of 51 above, 16 and 5 of 76 in the hot rows.
        let share = |n: usize, rows: usize| n as f64 / (100 * 128 * rows) as f64;
        assert!((share(total[0], 20) - 0.0392).abs() < 0.004);
        assert!((share(total[1], 4) - 0.2105).abs() < 0.01);
        assert!((share(total[2], 4) - 0.0658).abs() < 0.01);
        Ok(())
    }

    #[tokio::test]
    async fn names_are_stable_and_edits_survive_entry() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let (id, other) = (WorldId::parse("Cove42")?, WorldId::parse("REEF")?);
        landing(state, &id, false)?;
        landing(state, &other, false)?;
        let first = cells(state, &id);
        assert!(first != cells(state, &other));
        state.worlds.remove(&id);
        landing(state, &WorldId::parse("COVE42")?, false)?;
        assert!(first == cells(state, &id));
        state.worlds.get_mut(&id).unwrap().set_tile(
            1,
            0,
            TileCell::solid(ItemId::new(2).unwrap()),
        )?;
        landing(state, &id, false)?;
        assert_eq!(state.worlds[&id].get_tile(1, 0).unwrap().fg_raw, 2);
        Ok(())
    }
}
