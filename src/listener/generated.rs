//! Terrain of new worlds. `KELP_QA_TERRAIN=features` adds dungeons and islands.
#[cfg(test)]
use super::terrain;
use crate::base::{ComfortResult, Dimensions, Seed, TileId, TilePos};
#[cfg(test)]
use crate::integrations::comfort_world;
use crate::worlds::generation::{
    DungeonConfig, GenerationConfig, GenerationContext, GenerationStage, LandscapeConfig, Palette,
    SkyIslandConfig, TerrainPreset, WorldGenerator,
};
use crate::worlds::{Tile, World};
use comfort::prelude::*;

const LAVA: TileId = TileId(4);

/// Restricts the generator to tiles that the live server and its clients know.
fn config(dimensions: Dimensions, features: bool) -> GenerationConfig {
    let mut config = GenerationConfig::preset(TerrainPreset::Grassland, dimensions);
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
    // Rocks and caves come from the landscape.
    config.caves = None;
    config.features.landscape = Some(LandscapeConfig {
        tread: 4,
        clearing: 6,
        caves: 4,
        cover: (4, 6),
        pools: Some((LAVA, 4)),
    });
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
        ctx.put(TilePos::new(center, ctx.surface[center as usize]), bedrock);
        Ok(())
    }
}

/// The world every server generates for this name.
pub(super) fn make(id: &WorldId, width: u32, height: u32, features: bool) -> ComfortResult<World> {
    let side = |tiles: u32| {
        u16::try_from(tiles).map_err(|_| ComfortError::validation("unsupported terrain geometry"))
    };
    let size = Dimensions::new(side(width)?, side(height)?)?;
    let made = WorldGenerator::new()
        .world(id.as_str())
        // The same name always gives the same world, also after a restart.
        .seed(Seed::from_name(id.as_str()).0)
        .config(config(size, features))
        .stage(Entrance)
        .generate()?;
    Ok(made.world)
}

#[cfg(test)]
fn populate(state: &mut EngineState, id: &WorldId, features: bool) -> ComfortResult<()> {
    let target = state.try_ensure_world(id.clone())?;
    let world = make(id, target.width_tiles(), target.height_tiles(), features)?;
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
            let (cx, floor) = (w.width_tiles() / 2, (y + 1.8).round() as u32);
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

    /// Sizes of the connected areas for which `pick` holds.
    fn areas(world: &World, pick: impl Fn(TilePos, &Tile) -> bool) -> Vec<usize> {
        let mut left: std::collections::BTreeSet<_> = (0..world.dimensions().height())
            .flat_map(|y| (0..world.dimensions().width()).map(move |x| (x, y)))
            .map(|(x, y)| TilePos::new(x.into(), y.into()))
            .filter(|p| pick(*p, &world.grid().get(*p).unwrap()))
            .collect();
        let mut sizes = Vec::new();
        while let Some(first) = left.pop_first() {
            let mut area = vec![first];
            let mut next = 0;
            while next < area.len() {
                let p = area[next];
                next += 1;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    area.extend(left.take(&p.offset(dx, dy)));
                }
            }
            sizes.push(area.len());
        }
        sizes
    }

    #[test]
    fn ground_is_walkable_and_free_of_debris() -> ComfortResult<()> {
        for n in 0..200 {
            let id = WorldId::parse(format!("HILL{n}"))?;
            let world = make(&id, 128, 64, false)?;
            let grid = world.grid();
            let solid = |x, y| grid.is_solid(TilePos::new(x, y));
            let rows: Vec<i32> = (0..128)
                .map(|x| (0..64).find(|&y| solid(x, y)).unwrap())
                .collect();
            assert!(rows.windows(2).all(|w| (w[0] - w[1]).abs() <= 1), "{id}");
            let steps: Vec<usize> = (1..128).filter(|&x| rows[x] != rows[x - 1]).collect();
            assert!(steps.windows(2).all(|w| w[1] - w[0] >= 4), "{id}");
            assert!(rows[58..=70].iter().all(|y| *y == rows[64]), "{id}");
            // Whole caves, no holes of a few tiles.
            let caves = areas(&world, |p, t| !t.is_solid() && p.y > rows[p.x as usize]);
            assert!(!caves.is_empty() && caves.iter().all(|n| *n >= 24), "{id}");
        }
        Ok(())
    }

    #[test]
    fn rocks_lie_apart() -> ComfortResult<()> {
        for n in 0..200 {
            let id = WorldId::parse(format!("ROCK{n}"))?;
            let world = make(&id, 128, 64, n % 2 == 1)?;
            let grid = world.grid();
            let rock = |x, y| {
                grid.get(TilePos::new(x, y))
                    .is_some_and(|t| t.fg == TileId(10))
            };
            let all: Vec<(i32, i32)> = (0..64)
                .flat_map(|y| (0..128).map(move |x| (x, y)))
                .filter(|&(x, y)| rock(x, y))
                .collect();
            assert!((60..500).contains(&all.len()), "{id} {}", all.len());
            for (x, y) in all {
                let near = (-2..=2).flat_map(|b| (-2..=2).map(move |a| (a, b)));
                let found = near.filter(|&(a, b)| rock(x + a, y + b)).count();
                assert_eq!(found, 1, "{id} {x},{y}");
            }
        }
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
