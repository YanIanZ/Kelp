//! Measurements of this machine. Prints a Markdown table.
use super::args::Args;
use super::simulation;
use crate::base::*;
use crate::dialogs::render::{NativeRenderer, Renderer, TextRenderer};
use crate::dialogs::{DialogResponse, DialogSessions};
use crate::economy::{Bundle, Economy, TransactionBuilder};
use crate::entities::{Entities, Entity};
use crate::inventory::{Container, ContainerKind, ItemStack};
use crate::players::{PlayerManager, PlayerSnapshot};
use crate::testing;
use crate::worlds::editing::{Editor, Mask, Shape};
use crate::worlds::generation::{TerrainPreset, WorldGenerator};
use crate::worlds::{Authority, Tile, World};
use comfort::prelude::Aabb2D;
use std::hint::black_box;
use std::time::Instant;

struct Row {
    name: String,
    nanos: Vec<u64>,
}

struct Bench {
    rows: Vec<Row>,
    quick: bool,
}

impl Bench {
    /// Times `batch` calls per sample, for operations near the clock resolution.
    fn time<T>(
        &mut self,
        name: impl Into<String>,
        samples: usize,
        batch: u32,
        mut f: impl FnMut() -> T,
    ) {
        let samples = if self.quick {
            samples.div_ceil(10)
        } else {
            samples
        };
        (0..samples.div_ceil(10)).for_each(|_| drop(black_box(f())));
        let nanos = (0..samples)
            .map(|_| {
                let start = Instant::now();
                for _ in 0..batch {
                    black_box(f());
                }
                start.elapsed().as_nanos() as u64 / u64::from(batch)
            })
            .collect();
        self.rows.push(Row {
            name: name.into(),
            nanos,
        });
    }
    fn print(self) {
        println!("| Operation | samples | p50 | p95 | p99 | max |\n|---|--:|--:|--:|--:|--:|");
        for Row { name, mut nanos } in self.rows {
            nanos.sort_unstable();
            // Nearest rank, so that every value was actually measured.
            let at = |p: usize| show(nanos[(nanos.len() * p).div_ceil(100).max(1) - 1]);
            println!(
                "| {name} | {} | {} | {} | {} | {} |",
                nanos.len(),
                at(50),
                at(95),
                at(99),
                at(100)
            );
        }
    }
}
fn show(ns: u64) -> String {
    match ns {
        0..=9_999 => format!("{ns} ns"),
        10_000..=9_999_999 => format!("{:.1} µs", ns as f64 / 1e3),
        _ => format!("{:.1} ms", ns as f64 / 1e6),
    }
}

/// Resident memory in bytes as reported by `ps`.
fn resident() -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    Some(
        String::from_utf8(out.stdout)
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()?
            * 1024,
    )
}

pub(super) fn run(args: &Args) -> ComfortResult<()> {
    let mut b = Bench {
        rows: Vec::new(),
        quick: args.switch("quick"),
    };
    if cfg!(debug_assertions) {
        println!("WARNING: debug build. Use 'cargo run --release' for meaningful numbers.\n");
    }
    println!(
        "{} {}, {} threads available, single-threaded measurements\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().map_or(0, usize::from)
    );
    // Memory first, while the heap is small and has no reusable holes.
    let memory = memory()?;
    let sizes = worlds(&mut b)?;
    storage_layouts(&mut b);
    items_and_money(&mut b)?;
    interfaces(&mut b)?;
    space(&mut b)?;
    let ticks = if b.quick { 200 } else { 2000 };
    for players in [20, 100] {
        let nanos = simulation::simulate(players, ticks, 1)?
            .tick_micros
            .iter()
            .map(|us| us * 1000)
            .collect();
        b.rows.push(Row {
            name: format!("simulation tick, {players} players, 1 world"),
            nanos,
        });
    }
    b.print();
    println!("\n| World | tiles | snapshot | in-memory tiles |\n|---|--:|--:|--:|");
    sizes.iter().for_each(|s| println!("{s}"));
    println!("\n{memory}");
    Ok(())
}

fn world(preset: TerrainPreset, seed: u64, (w, h): (u16, u16)) -> ComfortResult<World> {
    Ok(WorldGenerator::new()
        .world("BENCH")
        .seed(seed)
        .terrain(preset)
        .dimensions(w, h)
        .enable_all()
        .generate()?
        .world)
}

fn worlds(b: &mut Bench) -> ComfortResult<Vec<String>> {
    let mut sizes = Vec::new();
    for size in [(50, 30), (100, 60), (200, 120), (500, 300)] {
        let samples = if size.0 >= 500 { 48 } else { 160 };
        let label = format!("{}x{}", size.0, size.1);
        // Different seeds and presets in every sample.
        let mut n = 0;
        let mut failed = None;
        b.time(format!("generate {label}, all presets"), samples, 1, || {
            n += 1;
            let made = world(TerrainPreset::ALL[n % 16], n as u64, size);
            failed = failed
                .take()
                .or(made.as_ref().err().map(|e| e.message().to_owned()));
        });
        if let Some(e) = failed {
            return Err(ComfortError::internal(e));
        }
        let w = world(TerrainPreset::Varied, 1, size)?;
        let bytes = w.to_snapshot()?;
        b.time(format!("encode snapshot {label}"), 200, 1, || {
            w.to_snapshot()
        });
        b.time(format!("load snapshot {label}"), 200, 1, || {
            World::from_snapshot(&bytes)
        });
        let area = w.dimensions().area() as usize;
        sizes.push(format!(
            "| {label} varied | {area} | {:.1} KiB | {:.1} KiB |",
            bytes.len() as f64 / 1024.0,
            (area * size_of::<Tile>()) as f64 / 1024.0
        ));
    }
    let mut w = world(TerrainPreset::Grassland, 1, (200, 120))?;
    let mut e = Editor::new(Authority::Server, 2000);
    let shape = Shape::circle(TilePos::new(100, 20), 5, true);
    let mut on = false;
    b.time("edit 97 tiles atomically (circle)", 1000, 1, || {
        on = !on;
        let tile = if on {
            Tile::solid(TileId(10))
        } else {
            Tile::AIR
        };
        e.draw(&mut w, shape, tile, &Mask::default(), 0).is_ok()
    });
    Ok(sizes)
}

/// The alternative to [`crate::worlds::TileGrid`]: separately allocated chunks.
struct Chunked {
    columns: usize,
    // Boxed on purpose: independent chunk allocation is what is being compared.
    #[allow(clippy::vec_box)]
    chunks: Vec<Box<[Tile; 256]>>,
}
impl Chunked {
    fn new(w: usize, h: usize) -> Self {
        let columns = w.div_ceil(16);
        Self {
            columns,
            chunks: (0..columns * h.div_ceil(16))
                .map(|_| Box::new([Tile::AIR; 256]))
                .collect(),
        }
    }
    fn get(&self, x: usize, y: usize) -> Tile {
        self.chunks[y / 16 * self.columns + x / 16][y % 16 * 16 + x % 16]
    }
    fn set(&mut self, x: usize, y: usize, t: Tile) {
        self.chunks[y / 16 * self.columns + x / 16][y % 16 * 16 + x % 16] = t;
    }
}

fn storage_layouts(b: &mut Bench) {
    let (w, h) = (500usize, 300usize);
    let mut dense =
        crate::worlds::TileGrid::new(Dimensions::new(w as u16, h as u16).expect("nonzero"));
    let mut chunked = Chunked::new(w, h);
    let mut rng = Seed(1).rng();
    let spots: Vec<_> = (0..4096)
        .map(|_| (rng.below(w as u64) as usize, rng.below(h as u64) as usize))
        .collect();
    let rock = Tile::solid(TileId(10));
    let at = |x: usize, y: usize| TilePos::new(x as i32, y as i32);
    b.time("dense: 4096 random writes", 500, 1, || {
        spots
            .iter()
            .for_each(|&(x, y)| drop(dense.set(at(x, y), rock)))
    });
    b.time("chunked: 4096 random writes", 500, 1, || {
        spots.iter().for_each(|&(x, y)| chunked.set(x, y, rock))
    });
    b.time("dense: 4096 neighbourhood reads", 500, 1, || {
        spots
            .iter()
            .map(|&(x, y)| {
                dense
                    .neighbors(at(x, y))
                    .filter(|(_, t)| t.is_solid())
                    .count()
            })
            .sum::<usize>()
    });
    b.time("chunked: 4096 neighbourhood reads", 500, 1, || {
        let solid =
            |x: usize, y: usize| usize::from(x < w && y < h && chunked.get(x, y).is_solid());
        spots
            .iter()
            .map(|&(x, y)| {
                solid(x.wrapping_sub(1), y)
                    + solid(x + 1, y)
                    + solid(x, y.wrapping_sub(1))
                    + solid(x, y + 1)
            })
            .sum::<usize>()
    });
    b.time("dense: full scan 500x300", 300, 1, || {
        dense.tiles().iter().filter(|t| t.is_solid()).count()
    });
    b.time("chunked: full scan 500x300", 300, 1, || {
        chunked
            .chunks
            .iter()
            .flat_map(|c| c.iter())
            .filter(|t| t.is_solid())
            .count()
    });
}

fn items_and_money(b: &mut Bench) -> ComfortResult<()> {
    let catalog = testing::items();
    let rock = testing::item(10);
    b.time("item lookup by ID", 1000, 1000, || {
        catalog.get(black_box(rock))
    });
    b.time("item lookup by tile", 1000, 1000, || {
        catalog.block(black_box(TileId(1020)))
    });
    b.time("item search", 1000, 10, || catalog.search("ore"));
    let mut e = Economy::new(testing::currencies());
    let mut bag = |n| {
        e.create_container(|id| {
            Ok(Container::new(id, ContainerKind::Backpack, 40)?.owned_by(testing::account(n)))
        })
    };
    let (one, two) = (bag(1)?, bag(2)?);
    let stock = Bundle::default()
        .item(rock, 1000)
        .money(&testing::pearl(), 1_000_000);
    e.execute(
        &catalog,
        TransactionBuilder::new("open", "bench")?.reward(testing::account(1), one, &stock),
        0,
    )?;
    let all = e.containers().clone();
    b.time(
        "inventory: stage transfer of 10 between 40-slot bags",
        2000,
        10,
        || {
            let mut tx = all.begin();
            tx.transfer(&all, &catalog, one, two, rock, 10)
        },
    );
    b.time("inventory: add to a 40-slot bag", 2000, 10, || {
        let mut tx = all.begin();
        tx.add(&all, &catalog, one, ItemStack::new(rock, 10))
    });
    let mut n = 0;
    let mut failures = 0;
    b.time("transaction: pay and move items, commit", 5000, 1, || {
        n += 1;
        let (a, z, x, y) = if n % 2 == 0 {
            (2, 1, two, one)
        } else {
            (1, 2, one, two)
        };
        let tx = TransactionBuilder::new(&format!("b{n}"), "bench").map(|t| {
            t.pay(
                testing::account(a),
                testing::account(z),
                &testing::pearl(),
                5,
            )
            .move_items(x, y, rock, 5)
        });
        failures += u32::from(tx.and_then(|t| e.execute(&catalog, t, 0)).is_err());
    });
    if failures > 0 {
        return Err(ComfortError::internal("benchmark transaction failed"));
    }
    Ok(())
}

fn interfaces(b: &mut Bench) -> ComfortResult<()> {
    let demo = super::content::demo;
    b.time("dialog: build", 2000, 10, || demo(true));
    let (rich, plain) = (demo(true)?, demo(false)?);
    b.time("dialog: render text", 2000, 10, || {
        TextRenderer.render(&rich, "t")
    });
    b.time("dialog: render native", 2000, 10, || {
        NativeRenderer.render(&plain, "t")
    });
    let mut sessions = DialogSessions::new(1000);
    let who = testing::session(1);
    b.time("dialog: open and answer", 2000, 1, || {
        sessions.open(who, plain.clone(), (), 0);
        let token = sessions
            .current(who)
            .map(|c| c.1.to_owned())
            .unwrap_or_default();
        let r = DialogResponse {
            token,
            action: Some("buy".into()),
            fields: [("amount".to_owned(), "3".to_owned())].into(),
        };
        sessions.respond(who, &r, 0, |_| true).is_ok()
    });
    Ok(())
}

fn space(b: &mut Bench) -> ComfortResult<()> {
    let mut e: Entities<()> = Entities::new(20_000);
    let mut rng = Seed(1).rng();
    for _ in 0..5000 {
        let body = Aabb2D::new(rng.unit() * 500.0, rng.unit() * 300.0, 0.8, 1.8)?;
        e.spawn(Entity {
            kind: testing::def("crab"),
            owner: None,
            body,
            velocity: Vec2::ZERO,
            data: (),
        })?;
    }
    b.time("entities: nearby 8 tiles, 5000 entities", 2000, 1, || {
        e.nearby(Vec2::new(rng.unit() * 500.0, rng.unit() * 300.0), 8.0)
            .len()
    });
    let w = world(TerrainPreset::Grassland, 1, (200, 120))?;
    let (from, grid) = (w.spawn(), w.grid());
    let far = (1..60).rev().map(|dx| from.offset(dx, 0)).find_map(|p| {
        (0..20)
            .map(|dy| p.offset(0, dy - 10))
            .find(|q| crate::worlds::navigation::standable(grid, *q))
    });
    if let Some(to) = far {
        b.time(format!("path of {} columns", to.x - from.x), 500, 1, || {
            crate::worlds::navigation::find_path(grid, from, to, 5000)
        });
    }
    Ok(())
}

fn memory() -> ComfortResult<String> {
    let mut out = format!(
        "| Memory | value |\n|---|--:|\n| tile | {} bytes |\n",
        size_of::<Tile>()
    );
    let Some(start) = resident() else {
        return Ok(out + "| resident memory | not available |");
    };
    let base = world(TerrainPreset::Grassland, 1, (100, 60))?;
    let before = resident().unwrap_or(start);
    let worlds: Vec<_> = (0..2000).map(|_| base.clone()).collect();
    let per_world = (resident().unwrap_or(before).saturating_sub(before)) / worlds.len() as u64;
    out += &format!(
        "| world 100x60, resident, average of 2000 | {:.1} KiB |\n",
        per_world as f64 / 1024.0
    );
    let before = resident().unwrap_or(start);
    let mut players = PlayerManager::new(0);
    for n in 1..=20_000u64 {
        let id = |k| ContainerId::new(2 * n + k).ok_or_else(|| ComfortError::internal("ID"));
        players.connect(
            testing::session(n),
            PlayerSnapshot::new(testing::account(n), &format!("P{n}"), id(0)?, id(1)?, 0)?,
        )?;
    }
    let per_player = (resident().unwrap_or(before).saturating_sub(before)) / 20_000;
    black_box((&worlds, &players));
    Ok(out
        + &format!(
            "| connected player without containers, average of 20000 | {per_player} bytes |"
        ))
}
