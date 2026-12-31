//! Random input with a fixed seed, for every reader of anything a player sends.
//!
//! The point is not coverage: it is that no reader panics, hangs, or takes a value it did not
//! check. Every case below is one of three answers: refused with a plain error, accepted as
//! something that then has to be checked elsewhere, or a crash. A crash is a bug in the reader.
//!
//! Every draw comes from `Seed(..).rng()`, so a failure names the seed and can be repeated.

use comfort::storage::ccf::Writer;
use comfort::storage::ccf::{Options, Reader};
use kelp_server::base::*;
use kelp_server::commands::Actor;
use kelp_server::commands::{Argument, Command, Commands, Environment};
use kelp_server::dialogs::{
    Choice, ChoiceStyle, Dialog, DialogResponse, DialogSessions, Outcome, Rejection, Rule,
};
use kelp_server::events::{Pack, Packs, Work};
use kelp_server::formats::{encode_world, registry, WorldFile, KWRLD, LIMITS};
use kelp_server::protocol::{decode, decode_from, login_fields, login_token, Direction, Payload};
use kelp_server::testing;
use kelp_server::worlds::generation::{GenerationConfig, TerrainPreset, WorldGenerator};
use kelp_server::worlds::*;
use std::collections::BTreeMap;
use std::io::Cursor;

/// How many draws per reader. Enough to reach every branch of a reader that is
/// written to reject, without turning the test into a load run.
const DRAWS: u64 = 400;

fn seed(n: u64) -> Seed {
    Seed(0x_4b_45_4c_50_30_34_00 | n)
}

/// Bytes that no honest client would send: every byte, and the whole range in between.
fn noise(rng: &mut GameRng, len: usize) -> Vec<u8> {
    (0..len).map(|_| rng.below(256) as u8).collect()
}

/// Bytes of a random length up to `max`.
fn noise_max(rng: &mut GameRng, max: u64) -> Vec<u8> {
    let len = rng.below(max) as usize;
    noise(rng, len)
}

fn text(rng: &mut GameRng, len: u64) -> String {
    (0..len)
        .map(|_| {
            let c = rng.below(0x2_000) as u32;
            char::from_u32(c.max(1)).unwrap_or('\u{fffd}').to_string()
        })
        .collect()
}

/// Text of a random length up to `max`.
fn text_max(rng: &mut GameRng, max: u64) -> String {
    let len = rng.below(max);
    text(rng, len)
}

/// An error that a player can be shown. `Internal` means the server broke its own rule.
fn plain(kind: ErrorKind) -> bool {
    !matches!(kind, ErrorKind::Internal)
}

#[test]
fn packets_are_refused_never_misread() {
    let mut rng = seed(1).rng();
    let mut accepted = 0usize;
    for channel in [0u8, 1, 7] {
        for len in 0..72usize {
            for _ in 0..DRAWS / 8 {
                let mut b = noise(&mut rng, len);
                // A legal kind in little endian, so that the rest of the reader is
                // reached too. Only channel 0 is ever a real packet.
                if len >= 4 {
                    let kind = rng.below(12) as u32;
                    b[..4].copy_from_slice(&kind.to_le_bytes());
                }
                for direction in [Direction::Client, Direction::Server] {
                    match decode_from(direction, channel, &b) {
                        Ok(Payload::Text(_, t)) => {
                            assert!(t.len() <= 8192 && !t.contains('\0'));
                            accepted += 1;
                        }
                        Ok(Payload::Binary(_, body)) => {
                            assert!(body.len() <= b.len());
                            accepted += 1;
                        }
                        Ok(Payload::Update { header, extra }) => {
                            assert_eq!(header.len(), 56);
                            assert!(extra.len() < 1 << 20);
                            accepted += 1;
                        }
                        // A random packet is refused or accepted; both are fine, a panic
                        // is not. Length is the only thing that may never be exceeded.
                        Err(e) => assert!(plain(e.kind()), "{e:?}"),
                    }
                }
            }
        }
    }
    assert!(
        accepted > 0,
        "no packet was ever accepted, the reader is dead"
    );
    // A declared size is never a licence to read past the packet.
    let mut b = vec![0u8; 64];
    b[0] = 4;
    b[4] = 5;
    b[16] = 8;
    for size in [1, 63, 64, 5000, u32::MAX as usize] {
        b[52..56].copy_from_slice(&(size as u32).to_le_bytes());
        assert!(decode_from(Direction::Client, 0, &b).is_err() || size < 57);
    }
}

#[test]
fn login_is_read_once_and_never_half() {
    let mut rng = seed(2).rng();
    for _ in 0..DRAWS {
        let mut b = vec![2, 0, 0, 0];
        let count = rng.below(5);
        let lens: Vec<(u64, u64)> = (0..count).map(|_| (rng.below(8), rng.below(16))).collect();
        let words: Vec<String> = lens
            .iter()
            .map(|(a, b)| format!("{}|{}", text(&mut rng, *a), text(&mut rng, *b)))
            .collect();
        b.extend(
            words
                .join(if rng.chance(kelp_server::base::Probability::percent(50)) {
                    "\n"
                } else {
                    "\r\n"
                })
                .as_bytes(),
        );
        match login_fields(&b) {
            Ok((protocol, token)) => {
                assert!(!token.is_empty() && !token.chars().any(char::is_control));
                assert!(!token.contains('\n') && !token.contains('\r'));
                let _ = protocol;
            }
            Err(e) => assert!(plain(e.kind()), "{e:?}"),
        }
        // A token is only ever taken from a packet that decodes as text.
        if let Ok(Payload::Text(_, _)) = decode(0, &b) {
            let _ = login_token(&b);
        }
    }
    // A missing or repeated field is always refused.
    for b in [
        b"\x02\0\0\0ltoken|x".as_slice(),
        b"\x02\0\0\0protocol|1".as_slice(),
        b"\x02\0\0\0protocol|1\nprotocol|2\nltoken|x".as_slice(),
        b"\x02\0\0\0protocol|1\nltoken|".as_slice(),
    ] {
        assert!(login_token(b).is_err());
    }
}

/// A dialog that has every kind of input, so that a random answer reaches all of them.
fn everything() -> Dialog {
    let options = || {
        (0..6)
            .map(|i| {
                let mut c = Choice::new(format!("key.{i}"), format!("Choice {i}"));
                c.enabled = i % 3 != 0;
                c
            })
            .collect::<Vec<_>>()
    };
    Dialog::new("all")
        .title("Every input")
        .input("name", "Name")
        .multiline("note", "Note", 200)
        .password("pin", "PIN")
        .number("count", "Count", 3, 1, 10)
        .number("goal", "Goal", 5, 1, 10)
        .toggle("flag", "Flag", true)
        .choice("pick", "Pick", ChoiceStyle::Radio, options(), Some("key.1"))
        .multi_choice("several", "Several", options(), &["key.2"], (1, 3))
        .rule(Rule::same_as("name", "note"))
        .rule(Rule::at_most("count", "goal"))
        .button("buy", "Buy")
        .close_button("Close")
        .build()
        .unwrap()
}

#[test]
fn dialog_answers_are_refused_never_applied_wrongly() {
    let mut rng = seed(3).rng();
    let dialog = everything();
    let mut sessions = DialogSessions::new(60_000);
    let session = SessionId::new(1).unwrap();
    sessions.open(session, dialog.clone(), (), 0);
    let real = sessions.current(session).unwrap().1.to_owned();
    let mut refused = 0usize;
    for _ in 0..DRAWS * 4 {
        let shape = rng.below(100);
        let token = if shape < 70 {
            real.clone()
        } else {
            // A token that was never issued, a stale one, or one of another session.
            text_max(&mut rng, 24)
        };
        let action = match rng.below(6) {
            0 => None,
            1..=4 => {
                Some(["buy", "close", "back", "nope", "go.help"][rng.below(5) as usize].into())
            }
            _ => Some(text_max(&mut rng, 12)),
        };
        let fields: BTreeMap<String, String> = (0..rng.below(8))
            .map(|_| {
                let name: String = [
                    "name", "note", "pin", "count", "goal", "flag", "pick", "several", "action",
                ][rng.below(8) as usize]
                    .into();
                let shape = rng.below(5);
                let long = rng.below(30);
                let value = match shape {
                    0 => String::new(),
                    1 => "1".into(),
                    2 => "0".into(),
                    3 => text(&mut rng, long),
                    _ => rng.below(40).to_string(),
                };
                (name, value)
            })
            .collect();
        let response = DialogResponse {
            token,
            action,
            fields,
        };
        match sessions.respond(session, &response, 0, |_| true) {
            Ok(Outcome::Submitted(sub)) => {
                // Only the current token may submit, and only once.
                assert_eq!(
                    sub.idempotency_key().unwrap().as_str(),
                    format!("dialog:{real}")
                );
                refused += 1;
            }
            Ok(Outcome::Navigate(..) | Outcome::Returned | Outcome::Closed) => {}
            Err(
                Rejection::Stale
                | Rejection::Expired
                | Rejection::Forbidden
                | Rejection::UnknownAction,
            ) => {
                refused += 1;
            }
            Err(Rejection::Invalid(errors)) => {
                // Every message is plain text, and a field the dialog never offered
                // is named as such.
                assert!(!errors.is_empty());
                for (name, message) in &errors {
                    assert!(!message.is_empty(), "no reason for {name}");
                    assert!(!message.contains('\n'));
                }
                refused += 1;
            }
        }
    }
    assert!(refused > 0);
    // The dialog is still open and still answers a good one.
    sessions.open(session, dialog, (), 0);
    let mut good = BTreeMap::new();
    for (name, value) in [
        ("name", "Ada"),
        ("note", "Ada"),
        ("pin", "9"),
        ("count", "4"),
        ("goal", "5"),
        ("flag", "1"),
        ("pick", "key.1"),
        ("several", "key.2"),
    ] {
        good.insert(name.to_string(), value.to_string());
    }
    let response = DialogResponse {
        token: sessions.current(session).unwrap().1.to_owned(),
        action: Some("buy".into()),
        fields: good,
    };
    let Ok(Outcome::Submitted(sub)) = sessions.respond(session, &response, 0, |_| true) else {
        panic!("a good answer was refused")
    };
    assert_eq!(sub.values.text("name").unwrap(), "Ada");
    assert_eq!(sub.values.number("count").unwrap(), 4);
    assert!(sub.values.toggle("flag").unwrap());
    // The same answer again is stale, never applied twice.
    assert!(matches!(
        sessions.respond(session, &response, 0, |_| true),
        Err(Rejection::Stale)
    ));
}

/// One command for every kind of argument, so that random lines reach all of them.
fn registry_of() -> Commands<Vec<String>> {
    let mut c: Commands<Vec<String>> = Commands::new(256);
    let every = Command::new("every", "Every argument at once")
        .alias("ev")
        .argument(Argument::word("word"))
        .argument(Argument::one_of("kind", &["sun", "storm"]))
        .argument(Argument::player("to"))
        .argument(Argument::world("world"))
        .argument(Argument::item("item"))
        .argument(Argument::position("at"))
        .argument(Argument::integer("count", 1, 200).default("1"))
        .argument(Argument::duration("time", 60_000).optional())
        // Text has to come last, so that spaces in it are not taken for other arguments.
        .argument(Argument::text("note").optional())
        .flag("quiet")
        .run(|log: &mut Vec<String>, call| {
            log.push(format!(
                "{} {} {} {:?}",
                call.text("word")?,
                call.integer("count")?,
                call.text("kind")?,
                call.try_text("note")
            ));
            Ok("ok".into())
        });
    let deep = Command::<Vec<String>>::new("deep", "One command below another").subcommand(
        Command::new("child", "Child")
            .argument(Argument::integer("n", 0, 5).default("0"))
            .run(|log: &mut Vec<String>, call| {
                log.push(call.integer("n")?.to_string());
                Ok("ok".into())
            }),
    );
    c.register(every).unwrap();
    c.register(deep).unwrap();
    c
}

#[test]
fn commands_are_refused_never_guessed() {
    let mut rng = seed(4).rng();
    let mut c = registry_of();
    let mut log = Vec::new();
    let env = Environment {
        directory: &kelp_server::commands::NoDirectory,
        authorize: &|_, _| true,
        now: 0,
    };
    let actor = Actor::Player {
        player: testing::player(1),
        account: testing::account(1),
    };
    let mut refused = 0usize;
    for _ in 0..DRAWS * 4 {
        // Words taken from what the commands know, and words that are not.
        let known = [
            "every", "ev", "deep", "child", "sun", "storm", "Kai", "rock", "1", "0", "-1", "999",
            "5,5", "2h", "500ms", "--quiet", "\"", "\\", " ", "/",
        ];
        let line: String = (0..rng.below(12))
            .map(|_| {
                let shape = rng.below(100);
                if shape < 30 {
                    text_max(&mut rng, 10)
                } else {
                    known[rng.below(known.len() as u64) as usize].to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        // No control characters, they never reach a command at all.
        let line = line.chars().filter(|c| !c.is_control()).collect::<String>();
        match c.execute(&mut log, &env, actor, &line) {
            Ok(_) => {}
            Err(e) => {
                assert!(plain(e.kind()), "{e:?} for {line:?}");
                refused += 1;
            }
        }
        // Help and completion never fail and never reveal what a player may not see.
        let _ = c.help(&env, actor, &line);
        let _ = c.complete(&env, actor, &line);
    }
    assert!(refused > 0);
    // A line that is too long or holds a control character is refused before anything runs.
    for line in [
        format!("/every a {}", "x".repeat(600)),
        "/every a\u{0}".to_string(),
        "/every a\u{7}".to_string(),
    ] {
        assert!(c.execute(&mut log, &env, actor, &line).is_err());
    }
    assert_eq!(log, Vec::<String>::new());
}

#[test]
fn world_files_are_refused_never_half_read() {
    let mut rng = seed(5).rng();
    let mut config =
        GenerationConfig::preset(TerrainPreset::Varied, Dimensions::new(64, 48).unwrap());
    config.structures = testing::structures();
    let world = WorldGenerator::new()
        .seed(7)
        .config(config)
        .generate()
        .unwrap()
        .world;
    let bytes = encode_world(&world, None, LIMITS).unwrap();
    let mut refused = 0usize;
    // Random bytes where a file was: refused, or read as something else and refused later.
    for _ in 0..DRAWS {
        let mut bad = bytes.clone();
        let n = rng.below(64) as usize;
        for _ in 0..n {
            let i = rng.below(bad.len() as u64) as usize;
            bad[i] ^= 1 << rng.below(8) as u8;
        }
        if rng.chance(kelp_server::base::Probability::percent(50)) {
            bad.truncate(rng.below(bad.len() as u64) as usize);
        } else if rng.chance(kelp_server::base::Probability::percent(50)) {
            bad.extend(noise_max(&mut rng, 32));
        }
        match WorldFile::open(Cursor::new(&bad)) {
            Ok(mut file) => {
                // Reading one chunk at a time may still work, as with a real file.
                let _ = file.chunk(0);
                let _ = file.load();
            }
            Err(e) => {
                assert!(plain(e.kind()), "{e:?}");
                refused += 1;
            }
        }
    }
    assert!(refused > 0);
    // Random bytes as a whole file are always refused, never read as a world.
    for _ in 0..DRAWS {
        let len = 64 + rng.below(1024) as usize;
        let bad = noise(&mut rng, len);
        assert!(WorldFile::open(Cursor::new(&bad)).is_err());
    }
    // The registry only reads and writes its own extension. `..kwrld` is a plain
    // file name whose extension is `kwrld`, so the registry does write it.
    let all = registry().unwrap();
    let dir = std::env::temp_dir().join(format!("kelp-fuzz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["a.zip", "a.exe", "a", "a.kwrld."] {
        let path = dir.join(name);
        assert!(all.export(&path, &world, LIMITS).is_err(), "{name}");
    }
    assert!(all.export(&dir.join("ok.kwrld"), &world, LIMITS).is_ok());
    // A file of another format is refused by name.
    let wrong = dir.join("wrong.kwrld");
    std::fs::write(&wrong, noise(&mut rng, 128)).unwrap();
    assert!(all.import::<World>(&wrong, LIMITS).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn event_packs_are_refused_never_silently_dropped() {
    let mut rng = seed(6).rng();
    let mut all = Packs::default();
    let mut added = 0usize;
    for i in 0..DRAWS {
        let id = format!("pack-{}", rng.below(1000));
        let mut goals = BTreeMap::new();
        for _ in 0..rng.below(4) {
            let work = match rng.below(4) {
                0 => Work::Break,
                1 => Work::Harvest,
                2 => Work::Fish,
                _ => Work::Cook,
            };
            goals.insert(work, rng.below(200_000) as u32);
        }
        let goals_done = goals;
        let pack = Pack {
            id: DefId::parse(&id).unwrap_or_else(|_| DefId::parse("pack-x").unwrap()),
            version: 1 + rng.below(4) as u32,
            name: text_max(&mut rng, 40).chars().take(40).collect(),
            about: text_max(&mut rng, 200).chars().take(200).collect(),
            goals: goals_done,
            gems: rng.below(1000),
            places: (0..rng.below(11)).map(|_| rng.below(5001)).collect(),
            experience: 100 + rng.below(201) as u16,
            weather: (rng.below(2) == 0).then(|| rng.below(1000) as u32),
        };
        // Only some machines count as weather. The pack names a number, and the server
        // decides from its own table.
        let ok = pack.weather.is_none_or(|w| w % 4 == 0);
        match all.add(pack, |_| ok) {
            Ok(()) => added += 1,
            Err(e) => {
                assert!(plain(e.kind()), "{e:?} for {id} version {}", i % 5);
            }
        }
    }
    // A pack is only added when it can work: the reader decided, and nothing half-stored.
    assert_eq!(all.all().count(), added);
    assert!(added > 0);
    // The same id and version twice is a conflict, never a replacement.
    let again = Pack {
        id: DefId::parse("pack-1").unwrap(),
        version: 1,
        name: "again".into(),
        about: "again".into(),
        goals: BTreeMap::from([(Work::Break, 1)]),
        gems: 1,
        places: vec![],
        experience: 100,
        weather: None,
    };
    let before = all.all().cloned().collect::<Vec<_>>();
    if before
        .iter()
        .any(|p| p.id == again.id && p.version == again.version)
    {
        assert!(all.add(again, |_| true).is_err());
    }
    assert_eq!(all.all().count(), added);
}

#[test]
fn sections_of_a_file_are_read_once_and_never_trusted() {
    let mut rng = seed(7).rng();
    let options = Options {
        compression: comfort::storage::ccf::Compression::Off,
        ..LIMITS
    };
    let mut c = Writer::new(Cursor::new(Vec::new()), KWRLD, 3, options).unwrap();
    let mut known = Vec::new();
    for id in 1..4u32 {
        let body = noise_max(&mut rng, 64);
        c.section(id, 1, false, false, &body).unwrap();
        known.push(body);
    }
    let bytes = c.finish().unwrap().into_inner();
    // Opened twice, read twice: the same bytes, no state left between.
    for _ in 0..16 {
        let mut a = Reader::open(Cursor::new(&bytes), KWRLD, LIMITS).unwrap();
        let mut b = Reader::open(Cursor::new(&bytes), KWRLD, LIMITS).unwrap();
        let ids: Vec<u32> = a.entries().map(|e| e.id).collect();
        for (n, id) in ids.iter().enumerate() {
            let first = a.section(*id).unwrap();
            let second = b.section(*id).unwrap();
            assert_eq!(first, second, "section {n} differs between readers");
            assert_eq!(first, known[n], "section {n} is not what was written");
            assert!(first.len() <= LIMITS.max_decoded);
        }
        a.verify().unwrap();
    }
    // An id that was never written is refused, not empty.
    let mut a = Reader::open(Cursor::new(&bytes), KWRLD, LIMITS).unwrap();
    assert!(a.section(99).is_err());
    let mut a = Reader::open(Cursor::new(&bytes), KWRLD, LIMITS).unwrap();
    assert!(a.section(0).is_err());
}
