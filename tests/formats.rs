//! `.kwrld` files: nothing is lost, and nothing that was tampered with is accepted.
use comfort::storage::ccf::{Compression, Options, Reader, Writer};
use kelp_server::base::*;
use kelp_server::formats::{encode_world, registry, WorldFile, KWRLD, LIMITS};
use kelp_server::testing;
use kelp_server::worlds::generation::*;
use kelp_server::worlds::*;
use std::io::Cursor;

fn made(preset: TerrainPreset, size: (u16, u16)) -> World {
    let mut config = GenerationConfig::preset(preset, Dimensions::new(size.0, size.1).unwrap());
    config.structures = testing::structures();
    let mut world = WorldGenerator::new()
        .seed(11)
        .config(config)
        .generate()
        .unwrap()
        .world;
    world.claim(testing::account(1)).unwrap();
    let mut tx = world.begin(5);
    let settings = WorldSettings {
        max_players: 7,
        ..world.settings().clone()
    };
    let detail = TileDetail {
        label: Some("Dock".into()),
        planted: Some((testing::item(1103), 5)),
        area: Some(Box::new(Area {
            tiles: vec![5, 9],
            ..Area::new(testing::account(2), "Bravo")
        })),
        ..Default::default()
    };
    tx.set_detail(&world, TilePos::new(3, 3), Some(detail))
        .unwrap();
    for (x, liquid) in [(4, Liquid::Water(7)), (5, Liquid::Lava(15))] {
        let tile = Tile::AIR.with_liquid(liquid).with_damage(200);
        tx.set(&world, TilePos::new(x, 3), tile).unwrap();
    }
    world.commit(tx, Authority::Server).unwrap();
    let edit = world.stage_policy(testing::account(1), Policy::Settings(settings), 9);
    world.apply_edit(&edit.unwrap()).unwrap();
    world
}
fn load(bytes: &[u8]) -> ComfortResult<World> {
    WorldFile::open(Cursor::new(bytes))?.load()
}

#[test]
fn every_world_returns_exactly_with_every_size_of_chunk() {
    for (n, preset) in TerrainPreset::ALL.into_iter().enumerate() {
        // Sizes that no chunk divides.
        let world = made(preset, [(100, 60), (97, 61), (200, 33)][n % 3]);
        for edge in [None, Some(8), Some(16), Some(32), Some(64)] {
            let bytes = encode_world(&world, edge, LIMITS).unwrap();
            let found = load(&bytes).unwrap();
            assert_eq!(found, world);
            assert_eq!(found.to_snapshot().unwrap(), world.to_snapshot().unwrap());
            assert_eq!(encode_world(&found, edge, LIMITS).unwrap(), bytes);
        }
    }
    let world = made(TerrainPreset::Varied, (100, 60));
    assert!(encode_world(&world, Some(10), LIMITS).is_err());
}

#[test]
fn single_chunks_are_read_without_the_others() {
    let world = made(TerrainPreset::Varied, (100, 60));
    let bytes = encode_world(&world, None, LIMITS).unwrap();
    let mut file = WorldFile::open(Cursor::new(&bytes)).unwrap();
    assert_eq!((file.id(), file.revision()), (world.id(), world.revision()));
    let mut area = 0;
    for chunk in 0..file.chunks() {
        let (rect, tiles) = file.chunk(chunk).unwrap();
        let wanted: Vec<Tile> = world.grid().region(rect).map(|(_, t)| t).collect();
        assert_eq!(tiles, wanted);
        area += rect.area();
    }
    assert_eq!(area, u64::from(world.dimensions().area()));
    assert!(file.chunk(file.chunks()).is_err());
    // Damage in one chunk does not reach the others, and never the world as a whole.
    let mut reader = Reader::open(Cursor::new(&bytes), KWRLD, LIMITS).unwrap();
    let stored: Vec<(u32, u32)> = reader.entries().map(|e| (e.id, e.stored)).collect();
    reader.verify().unwrap();
    let last = stored.last().unwrap();
    let mut bad = bytes.clone();
    let end = bad.len();
    bad[end - 1] ^= 1;
    let mut file = WorldFile::open(Cursor::new(&bad)).unwrap();
    assert!(file.chunk(last.0 - 256).is_err());
    assert!(file.chunk(0).is_ok());
    assert!(file.load().is_err());
}

#[test]
fn damaged_and_forged_files_are_refused() {
    let world = made(TerrainPreset::Varied, (100, 60));
    let bytes = encode_world(&world, None, LIMITS).unwrap();
    for i in (0..bytes.len()).step_by(13).chain(0..28) {
        let mut bad = bytes.clone();
        bad[i] ^= 0x20;
        assert!(load(&bad).is_err(), "byte {i}");
        assert!(load(&bytes[..i]).is_err(), "cut at {i}");
    }
    assert!(load(&[bytes.as_slice(), &[0]].concat()).is_err());
    // Correct checksums do not help if the content makes no sense.
    type Sections = Vec<(u32, u16, bool, Vec<u8>)>;
    let sections = || -> Sections {
        let mut reader = Reader::open(Cursor::new(&bytes), KWRLD, LIMITS).unwrap();
        let entries: Vec<_> = reader.entries().copied().collect();
        let read = |e: &comfort::storage::ccf::Entry| {
            (e.id, e.codec, e.optional, reader.section(e.id).unwrap())
        };
        entries.iter().map(read).collect()
    };
    let forge = |change: &dyn Fn(&mut Sections)| {
        let mut all = sections();
        change(&mut all);
        let options = Options {
            compression: Compression::Off,
            ..LIMITS
        };
        let mut out = Writer::new(Cursor::new(Vec::new()), KWRLD, all.len(), options).unwrap();
        for (id, codec, optional, data) in &all {
            out.section(*id, *codec, *optional, false, data).unwrap();
        }
        load(&out.finish().unwrap().into_inner())
    };
    let replace = |section: &mut Vec<u8>, from: &str, to: &str| {
        let text = String::from_utf8(section.clone()).unwrap();
        assert!(text.contains(from), "{text}");
        *section = text.replace(from, to).into_bytes();
    };
    assert_eq!(forge(&|_| ()).unwrap(), world);
    assert!(forge(&|s| drop(s.pop())).is_err(), "chunk missing");
    assert!(forge(&|s| drop(s.remove(3))).is_err(), "rights missing");
    let known = |s: &mut Sections| s.insert(6, (7, 1, true, b"later".to_vec()));
    assert_eq!(forge(&known).unwrap(), world, "optional and unknown");
    let needed = |s: &mut Sections| s.insert(6, (7, 1, false, b"later".to_vec()));
    assert!(forge(&needed).is_err(), "required and unknown");
    assert!(forge(&|s| s[0].1 = 9).is_err(), "codec");
    assert!(forge(&|s| replace(&mut s[0].3, "[100,60]", "[60000,60]")).is_err());
    assert!(forge(&|s| replace(&mut s[1].3, "\"edge\":32", "\"edge\":33")).is_err());
    assert!(forge(&|s| replace(&mut s[1].3, "\"edge\":32", "\"edge\":0")).is_err());
    // Terrain of another chunk of the same size.
    let swap = |s: &mut Sections| {
        let (a, b) = (s[6].3.clone(), s[7].3.clone());
        (s[6].3, s[7].3) = (b, a);
    };
    assert!(forge(&swap).is_err(), "fingerprint");
    let without_log = forge(&|s| drop(s.remove(5))).unwrap();
    assert!(without_log.audit().is_empty() && !world.audit().is_empty());
}

#[test]
fn files_are_published_once_and_only_under_their_extension() {
    let dir = std::env::temp_dir().join(format!("kelp-formats-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let (all, world) = (registry().unwrap(), made(TerrainPreset::Varied, (50, 30)));
    let path = dir.join("harbor.kwrld");
    all.export(&path, &world, LIMITS).unwrap();
    assert_eq!(all.import::<World>(&path, LIMITS).unwrap(), world);
    assert!(all.export(&path, &world, LIMITS).is_err(), "never replaced");
    assert!(all.export(&dir.join("harbor.zip"), &world, LIMITS).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
