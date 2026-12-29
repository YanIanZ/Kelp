use kelp_server::base::*;
use kelp_server::commands::*;
use kelp_server::testing::{account, item, player};

struct Names;
impl Directory for Names {
    fn player(&self, name: &str) -> Option<PlayerId> {
        ["kai", "moa kahuna"]
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))
            .map(|i| player(i as u64 + 1))
    }
    fn item(&self, name: &str) -> Option<ItemId> {
        (name == "rock").then(|| item(10))
    }
    fn suggest(&self, kind: &ArgumentKind, prefix: &str) -> Vec<String> {
        let all: &[&str] = if *kind == ArgumentKind::Player {
            &["Kai", "Moa Kahuna"]
        } else {
            &["rock"]
        };
        all.iter()
            .filter(|n| n.to_lowercase().starts_with(&prefix.to_lowercase()))
            .map(|n| n.to_string())
            .collect()
    }
}
const KAI: fn() -> Actor = || Actor::Player {
    player: player(1),
    account: account(1),
};

fn setup() -> Commands<Vec<String>> {
    let mut c = Commands::new(100);
    let give = Command::new("give", "Give an item")
        .alias("g")
        .requires(PermissionId::parse("item.give").unwrap())
        .argument(Argument::player("to"))
        .argument(Argument::item("item"))
        .argument(Argument::integer("count", 1, 200).default("1"))
        .argument(Argument::text("note").optional())
        .example("Kai rock 5")
        .run(|log: &mut Vec<String>, call| {
            log.push(format!(
                "{} {} {} {:?}",
                call.player("to")?,
                call.item("item")?,
                call.integer("count")?,
                call.try_text("note")
            ));
            Ok("Given.".into())
        });
    let time = Command::<Vec<String>>::new("weather", "Change the weather")
        .argument(Argument::one_of("kind", &["sun", "storm"]))
        .cooldown(1000)
        .run(|log, call| {
            log.push(call.text("kind")?.into());
            Ok("ok".into())
        });
    let world = Command::<Vec<String>>::new("world", "Manage worlds")
        .subcommand(
            Command::<Vec<String>>::new("info", "Show details")
                .argument(Argument::world("name"))
                .run(|log, call| {
                    log.push(call.world("name")?.to_string());
                    Ok("ok".into())
                }),
        )
        .subcommand(
            Command::new("lock", "Lock")
                .requires(PermissionId::parse("world.lock").unwrap())
                .run(|_, _| Ok("ok".into())),
        );
    c.register(give).unwrap();
    c.register(time).unwrap();
    c.register(world).unwrap();
    c
}

#[test]
fn parses_types_quotes_defaults_and_reports_usage() {
    let mut c = setup();
    let env = Environment {
        directory: &Names,
        authorize: &|_, _| true,
        now: 0,
    };
    let mut log = Vec::new();
    let mut run = |line: &str| {
        c.execute(&mut log, &env, Actor::Console, line)
            .map_err(|e| e.message().to_owned())
    };
    run(r#"/give "moa kahuna" rock"#).unwrap();
    run(r#"  G Kai rock 5   for  "you"  "#).unwrap();
    run("/world info reef-1").unwrap();
    let errors = [
        run("give kai rock 0").unwrap_err(),
        run("give nobody rock").unwrap_err(),
        run("give").unwrap_err(),
        run("weather fog").unwrap_err(),
        run("weather sun now").unwrap_err(),
        run("world").unwrap_err(),
        run("give \"kai rock").unwrap_err(),
        run("nope").unwrap_err(),
        run("give kai rock 5\nweather sun").unwrap_err(),
        run(&"x".repeat(600)).unwrap_err(),
    ];
    let expected = [
        "count: expected a number from 1 to 200",
        "no online player named 'nobody'",
        "missing <to>. Usage: /give <to> <item> [count 1..200] [note...]",
        "kind: expected one of sun, storm",
        "unexpected 'now'",
        "expected one of info, lock",
        "missing closing quote",
        "unknown command",
        "unsupported characters",
        "too long",
    ];
    for (e, x) in errors.iter().zip(expected) {
        assert!(e.contains(x), "{e:?} lacks {x:?}");
    }
    assert_eq!(
        log,
        [
            "plyr:2 item:10 1 None",
            r#"plyr:1 item:10 5 Some("for  \"you\"")"#,
            "REEF-1"
        ]
    );
}

#[test]
fn permissions_cooldowns_middleware_and_audit() {
    let mut c = setup();
    let nobody = |_: Actor, _: &PermissionId| false;
    let env = |now| Environment {
        directory: &Names,
        authorize: &nobody,
        now,
    };
    let mut log = Vec::new();
    let mut run = |c: &mut Commands<_>, line: &str, now| {
        c.execute(&mut log, &env(now), KAI(), line)
            .map(drop)
            .map_err(|e| (e.kind(), e.message().to_owned()))
    };
    // A forbidden command cannot be told apart from a missing one.
    let hidden = run(&mut c, "/give kai rock", 0).unwrap_err();
    assert_eq!(hidden, run(&mut c, "/nope", 0).unwrap_err());
    assert_eq!(hidden, run(&mut c, "/world lock", 0).unwrap_err());
    assert!(run(&mut c, "/weather fog", 10_000).is_err());
    assert!(
        run(&mut c, "/weather sun", 10_000).is_ok(),
        "a typo does not start the cooldown"
    );
    assert_eq!(
        run(&mut c, "/weather sun", 10_500).unwrap_err().0,
        ErrorKind::RateLimited
    );
    assert!(run(&mut c, "/weather sun", 11_000).is_ok());
    let burst = (0..10)
        .filter(|_| run(&mut c, "/world info a", 60_000).is_ok())
        .count();
    assert_eq!(burst, 5);
    c.middleware(|call| {
        if call.path == "weather" {
            Err(ComfortError::conflict("event in progress"))
        } else {
            Ok(())
        }
    });
    assert_eq!(
        run(&mut c, "/weather sun", 90_000).unwrap_err().1,
        "event in progress"
    );
    let audit: Vec<_> = c
        .audit()
        .iter()
        .map(|a| (a.path.as_str(), a.outcome.is_ok()))
        .collect();
    assert_eq!(
        audit[..4],
        [
            ("give", false),
            ("world lock", false),
            ("weather", false),
            ("weather", true)
        ]
    );

    let lines = c.help(&env(0), KAI(), "").unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l == "/weather <sun|storm> - Change the weather")
            && !lines.iter().any(|l| l.contains("give"))
    );
    assert!(c.help(&env(0), KAI(), "give").is_err());
    let all = c.help(&env(0), Actor::Console, "give").unwrap();
    assert_eq!(all[1..], ["Aliases: g", "Example: /give Kai rock 5"]);
    assert_eq!(
        c.help(&env(0), Actor::Console, "world").unwrap()[1],
        "/world info <name> - Show details"
    );
    let complete = |a, line: &str| c.complete(&env(0), a, line);
    assert_eq!(complete(Actor::Console, "/"), ["give", "weather", "world"]);
    assert_eq!(complete(KAI(), "/w"), ["weather", "world"]);
    assert_eq!(complete(KAI(), "/world "), ["info"]);
    assert_eq!(complete(KAI(), "/weather s"), ["sun", "storm"]);
    assert_eq!(complete(Actor::Console, "/give m"), ["Moa Kahuna"]);
    assert!(complete(KAI(), "/give m").is_empty());
}

#[test]
fn registration_rejects_ambiguity() {
    let ok = |_: &mut (), _: &Call| Ok("".into());
    let mut c: Commands<()> = Commands::new(1);
    c.register(Command::new("a", "").alias("b").run(ok))
        .unwrap();
    let bad = [
        Command::new("b", "").run(ok),
        Command::new("C", "").run(ok),
        Command::new("c", ""),
        Command::new("c", "")
            .run(ok)
            .subcommand(Command::new("d", "").run(ok)),
        Command::new("c", "")
            .argument(Argument::word("x").optional())
            .argument(Argument::word("y"))
            .run(ok),
        Command::new("c", "")
            .argument(Argument::text("x"))
            .argument(Argument::word("y"))
            .run(ok),
        Command::new("c", "")
            .argument(Argument::word("x"))
            .argument(Argument::word("x"))
            .run(ok),
        Command::new("c", "")
            .argument(Argument::integer("x", 5, 1))
            .run(ok),
        Command::new("c", "")
            .argument(Argument::integer("x", 1, 5).default("9"))
            .run(ok),
        Command::new("c", "")
            .subcommand(Command::new("d", "").run(ok))
            .subcommand(Command::new("e", "").alias("d").run(ok)),
    ];
    for (i, b) in bad.into_iter().enumerate() {
        assert!(c.register(b).is_err(), "case {i}");
    }
}
