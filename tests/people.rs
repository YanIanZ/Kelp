//! Health, chat, interaction hints, and command and permission builders.
use kelp_server::base::*;
use kelp_server::commands::*;
use kelp_server::entities::{Hit, Vitals};
use kelp_server::gameplay::*;
use kelp_server::messages::{Content, MessageKind, Recipient};
use kelp_server::permissions::*;
use kelp_server::players::Location;
use kelp_server::social::*;
use kelp_server::testing::{account, def, items, player};
use kelp_server::worlds::{Authority, Tile, World};

#[test]
fn vitals_regenerate_protect_and_kill_once() {
    let mut v = Vitals::new(100, 1000, 0).unwrap();
    assert!(Vitals::new(0, 0, 0).is_err());
    assert_eq!(v.damage(30, 500, 10_000), Hit::Hurt { left: 70 });
    assert_eq!(v.damage(30, 500, 10_499), Hit::Ignored);
    assert_eq!(v.health(10_999), 70);
    assert_eq!(v.health(12_500), 72);
    // Being hit does not restart the period that is already running.
    assert_eq!(v.damage(2, 0, 12_500), Hit::Hurt { left: 70 });
    assert_eq!(v.health(13_000), 71);
    assert_eq!(v.health(u64::MAX), 100);
    assert_eq!(v.heal(500, 13_000), 29);
    v.set_max(200, 13_000).unwrap();
    assert_eq!((v.health(13_000), v.max()), (200, 200));
    assert_eq!(v.damage(u32::MAX, 0, 14_000), Hit::Killed);
    assert_eq!(v.damage(1, 0, 15_000), Hit::Ignored);
    assert_eq!((v.heal(5, 15_000), v.health(99_999)), (0, 0));
    v.revive(2000, 20_000).unwrap();
    assert!(v.revive(0, 20_000).is_err());
    assert_eq!(v.damage(50, 0, 21_999), Hit::Ignored);
    assert_eq!(v.damage(199, 0, 22_000), Hit::Hurt { left: 1 });
    v.set_max(10, 22_000).unwrap();
    assert!(v.is_alive(), "a lower maximum never kills");
}

struct Room {
    permissions: Permissions,
    moderation: Moderation,
    relations: Relations,
    groups: Groups,
    online: Vec<Recipient>,
}
impl Room {
    /// Players 1 to 4. The first three are in REEF, spread along a row.
    fn new() -> Self {
        let online = (1..=4)
            .map(|n| Recipient {
                player: player(n),
                account: account(n),
                language: def("en"),
                location: Some(Location {
                    world: WorldId::parse(if n < 4 { "REEF" } else { "FAR" }).unwrap(),
                    position: Vec2::new(n as f32 * 10.0, 5.0),
                }),
            })
            .collect();
        Self {
            permissions: Permissions::default(),
            moderation: Moderation::default(),
            relations: Relations::default(),
            groups: Groups::default(),
            online,
        }
    }
    fn say(
        &self,
        chat: &mut Chat,
        n: u64,
        c: &Channel,
        text: &str,
        now: u64,
    ) -> ComfortResult<(Vec<u64>, String)> {
        let ctx = ChatContext {
            permissions: &self.permissions,
            moderation: &self.moderation,
            relations: &self.relations,
            groups: &self.groups,
            online: &self.online,
            now,
        };
        let spoken = chat.speak(&ctx, player(n), c, text)?;
        let heard = self
            .online
            .iter()
            .filter(|r| spoken.audience.includes(r, &self.permissions, now))
            .map(|r| r.player.get())
            .collect();
        let Content::Text(text) = &spoken.message.content else {
            panic!("chat is plain text")
        };
        let private = matches!(spoken.message.kind, MessageKind::Private { .. });
        assert_eq!(private, matches!(c, Channel::Private(_)));
        Ok((heard, text.plain()))
    }
}

#[test]
fn chat_reaches_the_right_people() {
    let mut r = Room::new();
    let mut chat = Chat::new(WordFilter::new(["Barnacle"]).unwrap()).unwrap();
    let mut t = 0;
    // Far enough apart that rate limits never apply here.
    let mut say = |r: &Room, n, c: &Channel, text: &str| {
        t += 60_000;
        r.say(&mut chat, n, c, text, t)
    };
    assert_eq!(say(&r, 1, &Channel::World, "Hi").unwrap().0, [1, 2, 3]);
    assert_eq!(say(&r, 1, &Channel::Local(10.0), "Hi").unwrap().0, [1, 2]);
    assert_eq!(say(&r, 4, &Channel::Global, "Hi").unwrap().0, [1, 2, 3, 4]);
    let to = Channel::Private(player(4));
    assert_eq!(say(&r, 2, &to, "Psst").unwrap().0, [2, 4]);
    assert!(say(&r, 2, &Channel::Private(player(9)), "x").is_err());
    assert!(say(&r, 9, &Channel::Global, "x").is_err());
    // Ignoring works without telling the speaker.
    r.relations.ignore(account(2), account(1)).unwrap();
    assert_eq!(say(&r, 1, &Channel::World, "Yo").unwrap().0, [1, 3]);
    assert_eq!(say(&r, 2, &Channel::World, "Yo").unwrap().0, [1, 2, 3]);
    // Staff channel looks absent to everyone else.
    let staff = Channel::Staff(PermissionId::parse("chat.staff").unwrap());
    let hidden = say(&r, 3, &staff, "x").unwrap_err();
    assert_eq!(hidden.message(), "no such channel");
    let allow = Grant::allow("chat.staff").unwrap();
    r.permissions.grant(None, account(3), allow, 0).unwrap();
    assert_eq!(say(&r, 3, &staff, "x").unwrap().0, [3]);
    assert!(say(&r, 1, &Channel::Group(GroupKind::Party), "x").is_err());
    let masked = say(&r, 1, &Channel::World, "You b.a.r.n.a.c.l.e!  barnacles ok").unwrap();
    assert_eq!(
        masked.1,
        "You ****************!  barnacles ok".replace('!', "")
    );
    for bad in ["", "   ", "a\u{202e}b", &"x".repeat(201)] {
        assert!(say(&r, 1, &Channel::World, bad).is_err(), "{bad:?}");
    }
    assert!(WordFilter::new(["two words"]).is_err());
}

#[test]
fn chat_limits_repeats_floods_and_mutes() {
    let mut r = Room::new();
    let mut chat = Chat::new(WordFilter::default()).unwrap();
    let world = Channel::World;
    assert!(r.say(&mut chat, 1, &world, "Hello", 0).is_ok());
    assert!(r.say(&mut chat, 1, &world, "HELLO ", 9_999).is_err());
    assert!(r.say(&mut chat, 1, &world, "Hello", 10_000).is_ok());
    let sent = (0..20)
        .filter(|i| r.say(&mut chat, 2, &world, &format!("m{i}"), 0).is_ok())
        .count();
    assert_eq!(sent, 5);
    chat.slow_mode(&Channel::Global, 5000);
    assert!(r.say(&mut chat, 3, &Channel::Global, "a", 0).is_ok());
    assert!(r.say(&mut chat, 3, &Channel::Global, "b", 4999).is_err());
    assert!(r.say(&mut chat, 3, &world, "b", 4999).is_ok());
    chat.slow_mode(&Channel::Global, 0);
    assert!(r.say(&mut chat, 3, &Channel::Global, "c", 5000).is_ok());
    let kind = SanctionKind::Mute;
    r.moderation
        .sanction(
            &r.permissions,
            None,
            account(3),
            kind,
            "Spam",
            Some(90_000),
            vec![],
            0,
        )
        .unwrap();
    let e = r.say(&mut chat, 3, &world, "d", 30_000).unwrap_err();
    assert!(e.message().starts_with("you are muted for 1m"), "{e}");
    assert!(r.say(&mut chat, 3, &world, "d", 90_000).is_ok());
}

#[test]
fn a_full_report_queue_never_holds_up_chat() {
    let mut r = Room::new();
    let mut chat = Chat::new(WordFilter::default()).unwrap();
    // Fill the queue of reports to its bound from many accounts, as a flood would.
    let mut made = 0usize;
    let mut from = 1_000u64;
    while made < MAX_OPEN_REPORTS {
        let reporter = account(from);
        for _ in 0..3 {
            if made == MAX_OPEN_REPORTS {
                break;
            }
            r.moderation
                .report(reporter, account(1), "rude in chat", 0)
                .unwrap();
            made += 1;
        }
        from += 1;
    }
    // The next report is refused, and the queue does not grow.
    assert_eq!(
        r.moderation
            .report(account(9_000), account(1), "rude in chat", 0)
            .unwrap_err()
            .kind(),
        ErrorKind::LimitExceeded
    );
    // Chat keeps working while the queue is full: the two never share a line.
    assert_eq!(
        r.say(&mut chat, 1, &Channel::World, "still talking", 0)
            .unwrap()
            .0,
        [1, 2, 3]
    );
    assert!(r.say(&mut chat, 2, &Channel::World, "and here", 0).is_ok());
}

#[test]
fn hints_list_only_what_can_be_used() {
    let mut w = World::new(
        WorldId::parse("HINT").unwrap(),
        Dimensions::new(20, 10).unwrap(),
    );
    let mut tx = w.begin(10);
    for x in [4, 6, 15] {
        tx.set(&w, TilePos::new(x, 5), Tile::decor(TileId(1031)))
            .unwrap();
    }
    tx.set(&w, TilePos::new(5, 7), Tile::decor(TileId(1016)))
        .unwrap();
    w.commit(tx, Authority::Server).unwrap();
    let mut all = Interactions::default();
    let light = InteractionBuilder::new("light", "lantern", Trigger::Activate).range(4.0);
    all.register(light.build().unwrap()).unwrap();
    let lift = InteractionBuilder::new("lift", "boulder", Trigger::Activate).tool("pickaxe");
    all.register(lift.build().unwrap()).unwrap();
    let catalog = items();
    let from = |x| Attempt {
        account: account(1),
        from: Vec2::new(x, 5.5),
        at: TilePos::new(-9, 0),
        trigger: Trigger::Activate,
        held: None,
        authorize: &|_| true,
    };
    // Visitors may not interact until the world allows it.
    assert!(all.available(&w, &catalog, &from(5.9)).is_empty());
    w.claim(account(1)).unwrap();
    let found = all.available(&w, &catalog, &from(5.9));
    let at: Vec<_> = found.iter().map(|(p, i)| (p.x, i.id.as_str())).collect();
    assert_eq!(at, [(6, "light"), (4, "light")]);
    assert!(all.available(&w, &catalog, &from(f32::NAN)).is_empty());
    assert!(all.available(&w, &catalog, &from(1e9)).is_empty());
}

fn env() -> Environment<'static> {
    Environment {
        directory: &NoDirectory,
        authorize: &|_, _| false,
        now: 0,
    }
}
fn staff() -> Commands<Vec<String>> {
    let mut c = Commands::new(8);
    let mute = Command::new("mute", "Silence a player")
        .argument(Argument::word("name"))
        .argument(Argument::duration("time", 7 * 86_400_000).default("10m"))
        .argument(Argument::text("reason").optional())
        .flag("silent")
        .flag("dry-run")
        .run(|log: &mut Vec<String>, call| {
            log.push(format!(
                "{} {} {:?} {} {}",
                call.text("name")?,
                call.duration("time")?,
                call.try_text("reason"),
                call.flag("silent"),
                call.flag("dry-run"),
            ));
            Ok("ok".into())
        });
    c.register(mute).unwrap();
    let goto = Command::new("goto", "Move")
        .argument(Argument::position("to"))
        .requires(PermissionId::parse("world.goto").unwrap())
        .run(|log: &mut Vec<String>, call| {
            log.push(format!("{:?}", call.position("to")?));
            Ok("ok".into())
        });
    c.register(goto).unwrap();
    c
}

#[test]
fn commands_understand_durations_positions_and_flags() {
    let mut c = staff();
    let mut run = |line: &str| {
        let mut log = Vec::new();
        c.execute(&mut log, &env(), Actor::Console, line)
            .map(|_| log.remove(0))
    };
    assert_eq!(run("/mute Kai").unwrap(), "Kai 600000 None false false");
    assert_eq!(
        run("/mute --silent Kai 1h30m --dry-run").unwrap(),
        "Kai 5400000 None true true"
    );
    // Inside the text a flag is just text.
    assert_eq!(
        run("/mute Kai 90s --silent said  --dry-run twice").unwrap(),
        "Kai 90000 Some(\"said  --dry-run twice\") true false"
    );
    assert_eq!(
        run("/mute \"--silent\" 2d").unwrap(),
        "--silent 172800000 None false false"
    );
    for bad in [
        "10",
        "m",
        "5m1h",
        "1h1h",
        "0s",
        "8d",
        "99999999999999999999s",
        "-5m",
    ] {
        let e = run(&format!("/mute Kai {bad}")).unwrap_err();
        assert!(e.message().contains("such as 10m"), "{bad}: {e}");
    }
    let e = run("/mute --loud Kai").unwrap_err();
    assert!(e.message().contains("unknown option --loud"), "{e}");
    assert!(
        e.message().contains("[--silent] [--dry-run] [reason...]"),
        "{e}"
    );
    assert_eq!(run("/goto 12,-4").unwrap(), "TilePos { y: -4, x: 12 }");
    for bad in ["12", "12,", "a,b", "1,2,3", "99999999999,1"] {
        assert!(run(&format!("/goto {bad}")).is_err(), "{bad}");
    }
}

#[test]
fn completion_and_suggestions_reveal_nothing() {
    let mut c = staff();
    let me = Actor::Player {
        player: player(1),
        account: account(1),
    };
    let complete = |line: &str| c.complete(&env(), Actor::Console, line);
    assert_eq!(complete("/mute --"), ["--silent", "--dry-run"]);
    assert_eq!(complete("/mute --silent Kai --"), ["--dry-run"]);
    assert_eq!(c.closest(&env(), me, "/mtue Kai"), Some("mute"));
    assert_eq!(c.closest(&env(), me, "/mute"), None, "already right");
    assert_eq!(c.closest(&env(), me, "/xyz"), None);
    assert_eq!(c.closest(&env(), me, "/gto"), None, "not allowed");
    assert_eq!(c.closest(&env(), Actor::Console, "/gto"), Some("goto"));
    assert_eq!(c.closest(&env(), me, &"m".repeat(5000)), None);
    let bad = Command::new("x", "")
        .flag("a")
        .flag("a")
        .run(|_, _| Ok("".into()));
    assert!(c.register(bad).is_err());
}

#[test]
fn role_builder_reports_mistakes() {
    let mut p = Permissions::default();
    let reef = WorldId::parse("REEF").unwrap();
    RoleBuilder::new("helper")
        .allow("chat.*")
        .deny("chat.global")
        .define(&mut p)
        .unwrap();
    let moderator = RoleBuilder::new("moderator")
        .inherits("helper")
        .allow_in(&reef, "world.edit")
        .define(&mut p)
        .unwrap();
    for bad in [
        RoleBuilder::new("Not A Slug"),
        RoleBuilder::new("x").allow("Chat Global").allow("chat.ok"),
        RoleBuilder::new("x").inherits("nobody"),
        RoleBuilder::new("helper"),
    ] {
        assert!(bad.define(&mut p).is_err());
    }
    p.assign_role(None, account(1), &moderator, None, 0)
        .unwrap();

    let mut known = PermissionCatalog::default();
    for id in ["chat.global", "chat.world", "world.edit"] {
        known.register(id, "Something").unwrap();
    }
    assert!(known.register("chat.world", "Again").is_err());
    assert!(known.register("chat.new", " ").is_err());
    let allowed = |scope: &Scope| -> Vec<bool> {
        known
            .explain(&p, account(1), scope, 0)
            .map(|(_, d)| d.allowed())
            .collect()
    };
    assert_eq!(allowed(&Scope::Global), [false, true, false]);
    assert_eq!(allowed(&Scope::World(reef)), [false, true, true]);
    let (_, typo) = RoleBuilder::new("t")
        .allow("caht.*")
        .allow("chat.*")
        .allow("world.edits")
        .build()
        .unwrap();
    assert_eq!(known.unknown(&typo), ["caht.*", "world.edits"]);
}
