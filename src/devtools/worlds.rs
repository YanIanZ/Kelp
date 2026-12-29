use super::args::{write, Args};
use crate::base::{ComfortError, ComfortResult, Dimensions, Seed, WorldId};
use crate::testing;
use crate::worlds::generation::{
    Generated, GenerationConfig, TerrainPreset, WorldGenerator, GENERATOR_VERSION,
};
use crate::worlds::survey::{find_seed, Survey};
use crate::worlds::{preview as image, World};
use std::collections::BTreeMap;

fn configure(args: &Args, preset: TerrainPreset) -> ComfortResult<GenerationConfig> {
    let (w, h) = args.size()?;
    let mut config = GenerationConfig::preset(preset, Dimensions::new(w, h)?);
    if args.switch("structures") {
        config.structures = testing::structures();
    }
    if args.switch("features") {
        config.features = testing::features();
    }
    Ok(config)
}
fn make(args: &Args) -> ComfortResult<(Generated, String)> {
    let preset = TerrainPreset::parse(args.text("preset")?.unwrap_or("grassland"))?;
    let seed = args.number("seed", 12345u64)?;
    let (w, h) = args.size()?;
    let config = configure(args, preset)?;
    let made = WorldGenerator::new()
        .world("PREVIEW")
        .seed(seed)
        .config(config)
        .generate()?;
    Ok((made, format!("{}-{seed}-{w}x{h}", preset.name())))
}
fn read(args: &Args, name: &str) -> ComfortResult<World> {
    args.required(name)?;
    World::from_snapshot(&args.file(name)?.unwrap_or_default())
}

pub(super) fn generate(args: &Args) -> ComfortResult<()> {
    let (made, name) = make(args)?;
    let report = serde_json::to_string_pretty(&made.report)
        .map_err(|e| ComfortError::internal(e.to_string()))?;
    println!("{report}");
    write(
        &args.output(&format!("{name}.world"))?,
        &made.world.to_snapshot()?,
    )
}

pub(super) fn preview(args: &Args) -> ComfortResult<()> {
    let (world, name) = match args.text("in")? {
        Some(_) => (read(args, "in")?, "world".into()),
        None => make(args).map(|(m, n)| (m.world, n))?,
    };
    let png = image::png(&world, args.number("scale", 6)?, &testing::color)?;
    write(&args.output(&format!("{name}.png"))?, &png)
}

pub(super) fn inspect(args: &Args) -> ComfortResult<()> {
    let world = read(args, "in")?;
    let (d, s) = (world.dimensions(), world.spawn());
    println!(
        "world {} {}x{} revision {}",
        world.id(),
        d.width(),
        d.height(),
        world.revision()
    );
    println!(
        "spawn {},{}  owner {:?}  regions {}  details {}",
        s.x,
        s.y,
        world.access().owner(),
        world.regions().len(),
        world.details().len()
    );
    if let Some((seed, version)) = world.origin() {
        println!("seed {} generator {version}", seed.0);
    }
    println!("terrain {:016x}", world.terrain_hash());
    let mut counts: BTreeMap<u16, usize> = BTreeMap::new();
    world
        .grid()
        .tiles()
        .iter()
        .for_each(|t| *counts.entry(t.fg.0).or_default() += 1);
    let items = testing::items();
    for (id, n) in counts {
        let name = items
            .block(crate::base::TileId(id))
            .map_or(if id == 0 { "(open)" } else { "?" }, |i| i.name.as_str());
        println!("{id:>6} {name:<14} {n}");
    }
    Ok(())
}

pub(super) fn validate(args: &Args) -> ComfortResult<()> {
    if args.text("in")?.is_some() {
        let world = read(args, "in")?;
        println!("{}: valid", world.id());
        return Ok(());
    }
    let seeds = args.number("seeds", 25u64)?.min(10_000);
    let id = WorldId::parse("CHECK")?;
    for preset in TerrainPreset::ALL {
        for seed in 0..seeds {
            let mut config = GenerationConfig::preset(preset, Dimensions::new(100, 60)?);
            config.structures = testing::structures();
            let run = || {
                WorldGenerator::new()
                    .world(id.as_str())
                    .seed(seed)
                    .config(config.clone())
                    .generate()
            };
            let at = |e: ComfortError| {
                ComfortError::internal(format!("{} seed {seed}: {e}", preset.name()))
            };
            let (a, b) = (run().map_err(at)?, run().map_err(at)?);
            if a.world != b.world || World::from_snapshot(&a.world.to_snapshot()?)? != a.world {
                return Err(ComfortError::internal(format!(
                    "{} seed {seed} is not reproducible",
                    preset.name()
                )));
            }
        }
    }
    println!(
        "{} presets x {seeds} seeds: valid and reproducible (generator {GENERATOR_VERSION})",
        TerrainPreset::ALL.len()
    );
    Ok(())
}

/// Many worlds in one image: all presets for one seed, or many seeds of one.
pub(super) fn gallery(args: &Args) -> ComfortResult<()> {
    let first = args.number("seed", 12345u64)?;
    let one = args.text("preset")?.map(TerrainPreset::parse).transpose()?;
    let count = args.number("count", 12u64)?.clamp(1, 64);
    let wanted: Vec<(TerrainPreset, u64)> = match one {
        Some(preset) => (0..count)
            .map(|n| (preset, first.wrapping_add(n)))
            .collect(),
        None => TerrainPreset::ALL.map(|p| (p, first)).into(),
    };
    let mut worlds = Vec::with_capacity(wanted.len());
    for (i, (preset, seed)) in wanted.into_iter().enumerate() {
        let made = WorldGenerator::new()
            .seed(seed)
            .config(configure(args, preset)?)
            .generate()?;
        println!("{:>3}  {} seed {seed}", i + 1, preset.name());
        worlds.push(made.world);
    }
    let png = image::sheet(&worlds, 4, args.number("scale", 2)?, &testing::color)?;
    write(&args.output("gallery.png")?, &png)
}

pub(super) fn difference(args: &Args) -> ComfortResult<()> {
    let (old, new) = (read(args, "in")?, read(args, "with")?);
    let png = image::difference(&old, &new, args.number("scale", 6)?, &testing::color)?;
    write(&args.output("difference.png")?, &png)
}

/// Measures a world, or searches for a seed that meets minimum values.
pub(super) fn survey(args: &Args) -> ComfortResult<()> {
    let show = |s: &Survey| {
        let percent = |n: usize| n * 100 / s.tiles.max(1);
        println!("solid      {:>7}  {}%", s.solid, percent(s.solid));
        println!("caves      {:>7}  {}%", s.covered, percent(s.covered));
        println!("water      {:>7}\nlava       {:>7}", s.water, s.lava);
        println!(
            "footings   {:>7}\nreachable  {:>7}",
            s.footings, s.reachable
        );
        println!("largest opening {}", s.largest_opening);
    };
    if args.text("in")?.is_some() {
        show(&Survey::of(&read(args, "in")?));
        return Ok(());
    }
    let preset = TerrainPreset::parse(args.text("preset")?.unwrap_or("grassland"))?;
    let config = configure(args, preset)?;
    let (reachable, caves) = (
        args.number("min-reachable", 0usize)?,
        args.number("min-caves", 0usize)?,
    );
    let (seed, made) = find_seed(
        &config,
        args.number("seed", 12345)?,
        args.number("attempts", 200u32)?.min(10_000),
        |s| s.reachable >= reachable && s.covered >= caves,
    )?;
    println!("{} seed {seed}", preset.name());
    show(&Survey::of(&made.world));
    Ok(())
}

pub(super) fn compare(args: &Args) -> ComfortResult<()> {
    let (a, b) = (read(args, "in")?, read(args, "with")?);
    let changes = a.grid().diff(b.grid())?;
    println!("{} tiles differ", changes.len());
    for (p, old, new) in changes.iter().take(20) {
        println!(
            "  {},{}: {}/{} -> {}/{}",
            p.x, p.y, old.fg.0, old.bg.0, new.fg.0, new.bg.0
        );
    }
    let same_origin = a.origin().map(|o: (Seed, u32)| o.0) == b.origin().map(|o| o.0);
    println!("same seed: {same_origin}");
    Ok(())
}
