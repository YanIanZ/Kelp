use kelp_server::base::*;
use kelp_server::dialogs::Rejection;
use kelp_server::economy::*;
use kelp_server::events::DomainEvent;
use kelp_server::gameplay::*;
use kelp_server::inventory::*;
use kelp_server::permissions::{Access, Grant, Permissions};
use kelp_server::security::{audit_economy, Guard, Mode, Rule};
use kelp_server::social::*;
use kelp_server::testing::{self, account, def, item, pearl, player};
use kelp_server::worlds::*;
use std::collections::BTreeSet;

const DAY: u64 = 86_400_000;

fn economy() -> (Economy, ContainerId) {
    let mut e = Economy::new(testing::currencies());
    let bag = e
        .create_container(|id| {
            Ok(Container::new(id, ContainerKind::Backpack, 10)?.owned_by(account(1)))
        })
        .unwrap();
    (e, bag)
}

#[test]
fn loot_follows_its_odds() {
    let t = LootTableBuilder::new("chest")
        .draws(2, 2)
        .item(3, item(2), 1, 3)
        .nothing(1)
        .bonus(Probability::percent(10), item(1023), 1)
        .build()
        .unwrap();
    assert_eq!(t.odds(item(2)), Probability::percent(75));
    let mut rng = Seed(1).rng();
    let (mut soil, mut gems) = (0, 0);
    for _ in 0..10_000 {
        let b = t.roll(&mut rng).unwrap();
        soil += b.items.get(&item(2)).copied().unwrap_or(0);
        gems += b.items.get(&item(1023)).copied().unwrap_or(0);
    }
    assert!((29_000..31_000).contains(&soil), "{soil}");
    assert!((900..1100).contains(&gems), "{gems}");
    assert!(
        LootTableBuilder::new("x").build().is_err(),
        "draws without entries"
    );
    assert!(LootTableBuilder::new("x")
        .item(1, item(1), 3, 2)
        .build()
        .is_err());
}

#[test]
fn crafting_is_atomic_and_cannot_repeat() {
    let catalog = testing::items();
    let (mut e, bag) = economy();
    let r = RecipeBuilder::new("plank")
        .cost(
            Bundle::default()
                .item(item(testing::DRIFTWOOD), 2)
                .money(&pearl(), 5),
        )
        .output(Bundle::default().item(item(1030), 4))
        .station("workbench")
        .level(3)
        .build()
        .unwrap();
    let bench = ["workbench".to_owned()];
    let stock = Bundle::default()
        .item(item(testing::DRIFTWOOD), 7)
        .money(&pearl(), 12);
    e.execute(
        &catalog,
        TransactionBuilder::new("s", "t")
            .unwrap()
            .reward(account(1), bag, &stock),
        0,
    )
    .unwrap();
    let craft =
        |key: &str, n, level, near: &[String]| r.craft(key, account(1), bag, n, level, near);
    assert!(
        craft("a", 1, 2, &bench).is_err()
            && craft("a", 1, 3, &[]).is_err()
            && craft("a", 0, 3, &bench).is_err()
    );
    assert!(
        e.execute(&catalog, craft("a", 3, 3, &bench).unwrap(), 0)
            .is_err(),
        "enough wood but not enough pearls"
    );
    let tx = craft("a", 2, 3, &bench).unwrap();
    e.execute(&catalog, tx.clone(), 0).unwrap();
    e.execute(&catalog, tx, 0).unwrap();
    let c = e.containers().get(bag).unwrap();
    assert_eq!(
        (
            c.count(item(1030)),
            c.count(item(testing::DRIFTWOOD)),
            e.balance(account(1), &pearl())
        ),
        (8, 3, 2)
    );
    let free = RecipeBuilder::new("dupe")
        .cost(Bundle::default().item(item(2), 1))
        .output(Bundle::default().item(item(2), 2));
    assert!(free.build().is_err());
    assert!(audit_economy(&e, &catalog).is_empty());
}

#[test]
fn plants_ripen_and_pay_out_once() {
    let catalog = testing::items();
    let (mut e, bag) = economy();
    let mut w = World::new(
        WorldId::parse("FARM").unwrap(),
        Dimensions::new(30, 30).unwrap(),
    );
    w.claim(account(1)).unwrap();
    let (ground, pos) = (TilePos::new(5, 10), TilePos::new(5, 9));
    let mut tx = w.begin(1);
    tx.set(&w, ground, Tile::solid(TileId(2))).unwrap();
    w.commit(tx, Authority::Server).unwrap();
    let loot = LootTableBuilder::new("kelp-harvest")
        .item(1, item(testing::KELP_WRAP), 2, 2)
        .build()
        .unwrap();
    let seed = item(testing::KELP_SEED);
    let give = TransactionBuilder::new("seeds", "test").unwrap();
    let give = give.reward(account(1), bag, &Bundle::default().item(seed, 2));
    e.execute(&catalog, give, 0).unwrap();
    fn field<'a>(
        (world, economy, catalog): (&'a World, &'a Economy, &'a kelp_server::items::ItemCatalog),
        bag: ContainerId,
        (who, at, now): (u64, TilePos, u64),
    ) -> Field<'a> {
        Field {
            world,
            economy,
            catalog,
            bag,
            at,
            now,
            account: account(who),
        }
    }
    assert!(
        field((&w, &e, &catalog), bag, (2, pos, 1000))
            .plant(seed)
            .is_err()
            && field((&w, &e, &catalog), bag, (1, pos, 1000))
                .plant(item(2))
                .is_err()
            && field((&w, &e, &catalog), bag, (1, TilePos::new(5, 3), 1000))
                .plant(seed)
                .is_err()
    );
    let held = |e: &Economy, what| e.containers().get(bag).unwrap().count(item(what));
    let work = field((&w, &e, &catalog), bag, (1, pos, 1000))
        .plant(seed)
        .unwrap();
    e.commit(work.prepared).unwrap();
    w.apply_edit(&work.edit).unwrap();
    assert_eq!(held(&e, testing::KELP_SEED), 1, "the seed is in the ground");
    assert!(
        field((&w, &e, &catalog), bag, (1, pos, 1000))
            .plant(seed)
            .is_err(),
        "occupied"
    );
    assert_eq!(
        [
            growth_percent(1000, 60_000, 31_000),
            growth_percent(1000, 60_000, 0)
        ],
        [50, 0]
    );
    let pick = |w: &World, e: &Economy, who, now| {
        field((w, e, &catalog), bag, (who, pos, now)).harvest(|_| Ok(&loot), Seed(1))
    };
    assert!(pick(&w, &e, 1, 60_999).is_err() && pick(&w, &e, 2, 61_000).is_err());
    let (first, _) = pick(&w, &e, 1, 61_000).unwrap();
    let (second, _) = pick(&w, &e, 1, 61_000).unwrap();
    e.commit(first.prepared).unwrap();
    w.apply_edit(&first.edit).unwrap();
    assert!(e.commit(second.prepared).is_err());
    assert_eq!(held(&e, testing::KELP_WRAP), 2);
    assert!(w.detail(pos).is_none() && pick(&w, &e, 1, 99_000).is_err());
}

#[test]
fn quests_progress_from_events_and_pay_once() {
    let catalog = testing::items();
    let (mut e, bag) = economy();
    let me = player(1);
    let broke = |p, n| DomainEvent::BlockBroken {
        player: player(p),
        world: WorldId::parse("A").unwrap(),
        pos: TilePos::new(0, 0),
        item: item(n),
    };
    let level = |n| DomainEvent::PlayerLevelled {
        player: me,
        level: n,
    };
    let dig = QuestBuilder::new("dig", "Dig")
        .objective("soil", "Break soil", Goal::Break(item(2)), 2)
        .objective("grow", "Reach level 3", Goal::Level, 3)
        .sequential()
        .reward(Bundle::default().money(&pearl(), 10))
        .build()
        .unwrap();
    let next = QuestBuilder::new("next", "Next")
        .objective("x", "x", Goal::Level, 1)
        .after("dig")
        .build()
        .unwrap();
    let mut log = QuestLog::default();
    assert_eq!(
        (log.status(&dig, 0), log.status(&next, 0)),
        (QuestStatus::Available, QuestStatus::Locked)
    );
    assert!(log.observe(&dig, me, &broke(1, 2), 0).is_empty() && log.start(&next, 0).is_err());
    log.start(&dig, 0).unwrap();
    assert!(log.start(&dig, 0).is_err());
    for event in [level(9), broke(2, 2), broke(1, 10), broke(1, 2)] {
        assert!(log.observe(&dig, me, &event, 0).is_empty());
    }
    assert_eq!(log.observe(&dig, me, &broke(1, 2), 0).len(), 1);
    assert_eq!(log.counts(&dig, 0), [(2, 2), (0, 3)]);
    assert!(log.claim(&dig, account(1), bag, 0).is_err());
    assert_eq!(
        log.observe(&dig, me, &level(4), 0).len(),
        2,
        "objective and quest"
    );
    for _ in 0..2 {
        let tx = log.claim(&dig, account(1), bag, 0).unwrap().unwrap();
        e.execute(&catalog, tx, 0).unwrap();
    }
    log.mark_claimed(&dig, 0).unwrap();
    assert!(log.claim(&dig, account(1), bag, 0).is_err() && log.abandon(&dig, 0).is_err());
    assert_eq!(
        (e.balance(account(1), &pearl()), log.status(&next, 0)),
        (10, QuestStatus::Available)
    );

    let daily = QuestBuilder::new("daily", "Daily")
        .objective("x", "x", Goal::Break(item(2)), 1)
        .daily(420)
        .build()
        .unwrap();
    // 16:59 and 17:00 UTC are on different days in WIB.
    let (before, after) = (DAY + 61_140_000, DAY + 61_200_000);
    log.start(&daily, before).unwrap();
    log.observe(&daily, me, &broke(1, 2), before);
    log.mark_claimed(&daily, before).unwrap();
    assert_eq!(
        (log.status(&daily, before), log.status(&daily, after)),
        (QuestStatus::Claimed, QuestStatus::Available)
    );
    let feat = QuestBuilder::achievement("feat", "Feat")
        .objective("x", "x", Goal::Break(item(2)), 1)
        .build()
        .unwrap();
    let events = log.observe(&feat, me, &broke(1, 2), 0);
    assert!(matches!(events[1], DomainEvent::AchievementUnlocked { .. }));
    let json = serde_json::to_string(&log).unwrap();
    assert_eq!(serde_json::from_str::<QuestLog>(&json).unwrap(), log);
}

#[test]
fn dialogue_and_npcs() {
    let tree = DialogueTreeBuilder::new("elder")
        .say("hello", "Welcome to the reef.")
        .answer("Who are you?", "who")
        .act("Any work?", "start:dig")
        .act("I finished.", "secret")
        .after_quest(def("dig"))
        .say("who", "I keep the tides.")
        .answer("Back", "hello")
        .build()
        .unwrap();
    let npc = NpcBuilder::new("elder", "Elder")
        .dialogue(def("elder"))
        .quest(def("dig"))
        .build()
        .unwrap();
    let none = BTreeSet::new();
    let d = npc.dialog(&tree, "hello", &none).unwrap();
    assert_eq!(
        d.buttons().map(|b| b.action.as_str()).collect::<Vec<_>>(),
        ["choice.0", "choice.1", "close"]
    );
    assert_eq!(
        tree.choose("hello", "choice.0", &none)
            .unwrap()
            .next
            .as_deref(),
        Some("who")
    );
    for forged in ["choice.2", "choice.9", "choice.-1", "close"] {
        assert!(tree.choose("hello", forged, &none).is_err(), "{forged}");
    }
    assert!(tree
        .choose("hello", "choice.2", &[def("dig")].into())
        .is_ok());
    assert!(DialogueTreeBuilder::new("x")
        .say("a", "A")
        .answer("b", "missing")
        .build()
        .is_err());
    assert!(
        DialogueTreeBuilder::new("x")
            .say("a", "A")
            .say("b", "B")
            .build()
            .is_err(),
        "unreachable"
    );
    assert!(DialogueTreeBuilder::new("x").build().is_err());

    let quest = |id: &str, after: &str| {
        QuestBuilder::new(id, id)
            .objective("x", "x", Goal::Break(item(2)), 1)
            .after(after)
            .build()
            .unwrap()
    };
    let mut pack = ContentPack {
        dialogues: vec![tree],
        npcs: vec![npc],
        quests: vec![],
        ..ContentPack::default()
    };
    assert_eq!(
        pack.check(&testing::items()),
        ["elder refers to unknown quest dig"]
    );
    pack.quests = vec![quest("dig", "b"), quest("b", "dig")];
    assert_eq!(
        pack.check(&testing::items()).len(),
        2,
        "circular prerequisites"
    );
    pack.quests = vec![QuestBuilder::new("dig", "Dig")
        .objective("x", "x", Goal::Break(item(77)), 1)
        .build()
        .unwrap()];
    assert_eq!(
        pack.check(&testing::items()),
        ["dig refers to unknown item:77"]
    );
    assert_eq!(
        ContentPack::from_json(&pack.to_json().unwrap()).unwrap(),
        pack
    );
}

#[test]
fn interactions_enforce_every_requirement() {
    let catalog = testing::items();
    let mut w = World::new(
        WorldId::parse("A").unwrap(),
        Dimensions::new(30, 30).unwrap(),
    );
    let ore = TilePos::new(10, 10);
    let mut tx = w.begin(1);
    tx.set(&w, ore, Tile::solid(TileId(1020))).unwrap();
    w.commit(tx, Authority::Server).unwrap();
    w.claim(account(1)).unwrap();
    let mut all = Interactions::default();
    let mine = InteractionBuilder::new("mine", "copper-ore", Trigger::Activate)
        .range(3.0)
        .tool("pickaxe")
        .access(Access::Build)
        .build()
        .unwrap();
    all.register(mine.clone()).unwrap();
    assert!(all.register(mine).is_err());
    let pick = catalog.by_slug("coral-pick");
    let attempt = |who, x: f32, held, at, trigger| {
        let a = Attempt {
            account: account(who),
            from: Vec2::new(x, 10.5),
            at,
            trigger,
            held,
            authorize: &|_| true,
        };
        all.resolve(&w, &catalog, &a)
            .map(|i| i.id.clone())
            .map_err(|e| e.message().to_owned())
    };
    use Trigger::*;
    assert_eq!(attempt(1, 8.0, pick, ore, Activate), Ok(def("mine")));
    let errors = [
        attempt(1, 6.0, pick, ore, Activate),
        attempt(2, 8.0, pick, ore, Activate),
        attempt(1, 8.0, None, ore, Activate),
        attempt(1, 8.0, pick, ore, Touch),
        attempt(1, 8.0, pick, TilePos::new(99, 0), Activate),
    ];
    let expected = [
        "out of reach",
        "not allowed here",
        "needs a different tool",
        "nothing to interact with",
        "tile outside the world",
    ];
    assert_eq!(errors.map(Result::unwrap_err), expected);
}

#[test]
fn rounds_and_leaderboards() {
    let rules = RoundRules {
        min_players: 2,
        max_players: 2,
        countdown_ms: 10,
        length_ms: 100,
    };
    let mut r = Round::new(rules).unwrap();
    r.join(player(1)).unwrap();
    assert!(r.update(0).is_none());
    r.join(player(2)).unwrap();
    assert!(r.join(player(3)).is_err());
    r.update(0);
    r.leave(player(2));
    assert_eq!(r.phase(), RoundPhase::Waiting);
    r.join(player(2)).unwrap();
    r.update(0);
    assert!(r.join(player(1)).is_err() && r.score(player(1), 1).is_err());
    assert_eq!(r.update(10), Some(RoundPhase::Running { until: 110 }));
    r.score(player(2), 5).unwrap();
    assert!(r.score(player(3), 5).is_err());
    assert_eq!(
        (r.update(110), r.standings()[0]),
        (Some(RoundPhase::Finished), (player(2), 5))
    );

    let mut b = Leaderboard::new(2);
    assert!(
        b.submit(account(1), 5, 0) && b.submit(account(2), 5, 1) && !b.submit(account(1), 4, 2)
    );
    assert!(
        !b.submit(account(3), 5, 3),
        "a tie does not displace earlier scores"
    );
    assert!(b.submit(account(3), 6, 4));
    assert_eq!(
        (b.top(9), b.rank(account(2))),
        (vec![(account(3), 6), (account(1), 5)], None)
    );
    let e = GameEvent::new("tide", "High Tide", 10, 20).unwrap();
    assert!(
        !e.is_active(9)
            && e.is_active(10)
            && !e.is_active(20)
            && GameEvent::new("x", "x", 5, 5).is_err()
    );
}

#[test]
fn relations_groups_and_mail() {
    let [a, b, c] = [1, 2, 3].map(account);
    let mut r = Relations::default();
    assert!(!r.request(a, b).unwrap() && r.request(b, a).unwrap() && r.are_friends(b, a));
    assert!(r.request(a, b).is_err() && r.request(a, a).is_err());
    r.ignore(b, a).unwrap();
    assert!(!r.are_friends(a, b) && !r.request(a, b).unwrap());
    assert_eq!(
        r.requests_to(b).count(),
        0,
        "an ignored request is not recorded"
    );

    let mut g = Groups::default();
    let id = def("tide-guild");
    g.create(id.clone(), GroupKind::Guild, "Tide", a).unwrap();
    assert!(g.create(def("x"), GroupKind::Guild, "Other", a).is_err());
    assert!(g.accept(&id, b, 0).is_err() && g.invite(&id, b, c, 9).is_err());
    g.invite(&id, a, b, 10).unwrap();
    assert!(
        g.accept(&id, b, 10).is_err() && g.accept(&id, b, 0).is_err(),
        "expired, then used up"
    );
    for x in [b, c] {
        g.invite(&id, a, x, 10).unwrap();
        g.accept(&id, x, 0).unwrap();
    }
    assert!(g.set_rank(&id, b, b, Rank::Leader).is_err() && g.remove(&id, b, c).is_err());
    g.set_rank(&id, a, c, Rank::Officer).unwrap();
    assert!(g.remove(&id, c, a).is_err());
    g.remove(&id, a, a).unwrap();
    let leaders: Vec<_> = g
        .get(&id)
        .unwrap()
        .members()
        .iter()
        .filter(|(_, r)| **r == Rank::Leader)
        .map(|(a, _)| *a)
        .collect();
    assert_eq!(leaders, [c]);
    g.remove(&id, c, b).unwrap();
    g.remove(&id, c, c).unwrap();
    assert!(g.get(&id).is_err());

    let mut m = Mailbox::default();
    let parcel = Parcel {
        container: ContainerId::new(5).unwrap(),
        revision: 1,
        item: item(2),
        count: 3,
        gems: 0,
    };
    let gift = m.deliver(None, "", Some(parcel), 0).unwrap();
    m.deliver(Some(a), "Hi", None, 0).unwrap();
    assert!(m.deliver(None, "bad\n", None, 0).is_err() && m.deliver(None, "", None, 0).is_err());
    let late = Mailbox::LIFE_MS;
    assert_eq!(
        (m.expire(late), m.letters().len()),
        (1, 1),
        "goods that wait outlive the expiry"
    );
    m.taken(gift).unwrap();
    assert_eq!((m.expire(late), m.letters().len()), (1, 0));
    // Nobody floods a mailbox, and a full one gives up only what was read.
    for n in 0..Mailbox::CAPACITY as u64 {
        let from = AccountId::new(100 + n / Mailbox::UNREAD as u64);
        m.deliver(from, "Hi", None, late).unwrap();
    }
    assert!(m.deliver(AccountId::new(100), "Hi", None, late).is_err());
    assert!(m.deliver(Some(b), "Hi", None, late).is_err());
    let first = m.letters()[3].id;
    m.read(first).unwrap();
    m.deliver(Some(b), "Hi", None, late).unwrap();
    assert!(m.get(first).is_err());
    assert_eq!(m.letters().len(), Mailbox::CAPACITY);
    m.deliver(Some(b), "", Some(parcel), late).unwrap();
}

#[test]
fn moderation_is_authorized_and_retained() {
    let [staff, admin, user] = [1, 2, 3].map(account);
    let mut p = Permissions::default();
    for g in ["moderation.mute", "moderation.view"] {
        p.grant(None, staff, Grant::allow(g).unwrap(), 0).unwrap();
    }
    p.grant(None, admin, Grant::allow("*").unwrap(), 0).unwrap();
    let mut m = Moderation::default();
    let mut act =
        |by, target, kind, until| m.sanction(&p, by, target, kind, "spamming", until, vec![], 100);
    use SanctionKind::*;
    assert!(act(Some(user), staff, Mute, None).is_err());
    assert!(act(Some(staff), user, Ban, None).is_err(), "may only mute");
    assert!(act(Some(staff), admin, Mute, None).is_err(), "immune");
    assert!(
        act(Some(staff), staff, Mute, None).is_err() && act(None, user, Mute, Some(100)).is_err()
    );
    let mute = act(Some(staff), user, Mute, Some(200)).unwrap();
    assert!(
        m.active(user, Mute, 199).is_some()
            && m.active(user, Mute, 200).is_none()
            && m.active(user, Ban, 150).is_none()
    );
    // One appeal, by whom it is about, decided once by somebody else who has the right.
    assert!(m.appeal(staff, mute, "not my own", 110).is_err());
    m.appeal(user, mute, "it was my brother", 110).unwrap();
    assert!(m.appeal(user, mute, "it was my brother", 111).is_err());
    assert!(m.open_appeals(&p, user, 112).is_err());
    assert_eq!(m.open_appeals(&p, staff, 112).unwrap().len(), 1);
    assert!(m.open_appeals(&p, staff, 200).unwrap().is_empty(), "over");
    assert!(m.decide(&p, user, (mute, true), "please", 113).is_err());
    let kept = m.decide(&p, staff, (mute, false), "same address", 113);
    assert_eq!(kept.unwrap(), user);
    assert!(m.active(user, Mute, 114).is_some());
    assert!(m.decide(&p, staff, (mute, true), "changed", 114).is_err());
    m.revoke(&p, staff, mute, "appeal accepted", 150).unwrap();
    assert!(
        m.active(user, Mute, 151).is_none() && m.revoke(&p, staff, mute, "again", 151).is_err()
    );
    assert!(m.history(&p, user, user, 0).is_err());
    assert_eq!(
        m.history(&p, staff, user, 0).unwrap()[0]
            .revoked
            .as_ref()
            .unwrap()
            .1,
        150
    );
    let sent = (0..5)
        .filter(|_| m.report(user, staff, "rude in chat", 0).is_ok())
        .count();
    assert_eq!((sent, m.open_reports(&p, staff, 0).unwrap().len()), (3, 3));
    let id = m.open_reports(&p, staff, 0).unwrap()[0].id;
    m.close_report(&p, staff, id, 160).unwrap();
    // The mute ended at 150, the report was closed at 160.
    assert_eq!(m.purge(1059, 900, 1000), 0);
    assert_eq!(m.purge(1060, 900, 1000), 1, "open reports stay");
    assert_eq!((m.purge(1149, 900, 1000), m.purge(1150, 900, 1000)), (0, 1));
    let json = serde_json::to_string(&m).unwrap();
    let back: Moderation = serde_json::from_str(&json).unwrap();
    assert_eq!(back.open_reports(&p, staff, 0).unwrap().len(), 2);
}

#[test]
fn a_full_report_queue_refuses_new_reports_and_keeps_operators_in() {
    let [staff, user] = [1, 2].map(account);
    let mut p = Permissions::default();
    p.grant(None, staff, Grant::allow("moderation.view").unwrap(), 0)
        .unwrap();
    let mut m = Moderation::default();
    // Many accounts report in, up to the fixed limit. One account makes three.
    let mut made = 0u64;
    let mut from = 10u64;
    while made < MAX_OPEN_REPORTS as u64 {
        let reporter = account(from);
        for _ in 0..3 {
            if made == MAX_OPEN_REPORTS as u64 {
                break;
            }
            let id = m.report(reporter, user, "rude in chat", 0).unwrap();
            made += 1;
            assert_eq!(id, made);
        }
        from += 1;
    }
    assert_eq!(made as usize, MAX_OPEN_REPORTS);
    // The queue is full: a new report is refused, and the count does not grow.
    let extra = account(9_000);
    let overflow = m.report(extra, user, "rude in chat", 60_000);
    assert_eq!(
        overflow.unwrap_err().kind(),
        ErrorKind::LimitExceeded,
        "a full queue took another report"
    );
    assert_eq!(
        m.open_reports(&p, staff, 0).unwrap().len(),
        MAX_OPEN_REPORTS
    );
    // An operator may still read the queue while it is full.
    assert!(m.open_reports(&p, user, 0).is_err(), "no right to read");
    // Closing one makes room for exactly one more.
    let first = m.open_reports(&p, staff, 0).unwrap()[0].id;
    m.close_report(&p, staff, first, 60_000).unwrap();
    m.report(extra, user, "rude in chat", 60_000).unwrap();
    assert!(m
        .report(account(9_001), user, "rude in chat", 60_000)
        .is_err());
    // Restart keeps the bound and the open reports.
    let json = serde_json::to_string(&m).unwrap();
    let back: Moderation = serde_json::from_str(&json).unwrap();
    assert_eq!(
        back.open_reports(&p, staff, 60_000).unwrap().len(),
        MAX_OPEN_REPORTS
    );
}

#[test]
fn guard_records_and_enforces() {
    let w = World::new(
        WorldId::parse("A").unwrap(),
        Dimensions::new(30, 30).unwrap(),
    );
    let (from, near, far) = (Vec2::new(5.0, 5.0), TilePos::new(6, 5), TilePos::new(25, 5));
    let guard = |mode| Guard::new(mode, 5.0, 3, 1000).unwrap();
    let mut g = guard(Mode::Enforce);
    let a = account(1);
    assert!(g.check_tile_action(&w, a, from, near, 0).is_ok());
    assert!(g.check_tile_action(&w, a, from, far, 0).is_err());
    assert!(g.check_tile_action(&w, a, from, near, 0).is_ok());
    assert_eq!(
        g.check_tile_action(&w, a, from, near, 0)
            .unwrap_err()
            .kind(),
        ErrorKind::RateLimited
    );
    assert_eq!(
        (g.score(a, 0), g.score(a, 10_000), g.score(a, 40_000)),
        (4, 3, 0)
    );
    let mut g = guard(Mode::Observe);
    assert!(
        g.check_tile_action(&w, a, from, far, 0).is_ok(),
        "observe lets it through"
    );
    let e = g.evidence().iter().next().unwrap();
    assert!(e.rule == Rule::Reach && !e.enforced && e.detail.contains("(25,5)"));
    assert!(
        g.check_dialog(a, &Rejection::Stale, 0).is_ok() && g.evidence().len() == 1,
        "late answers are normal"
    );
    g.check_dialog(a, &Rejection::UnknownAction, 0).unwrap();
    assert_eq!(g.score(a, 0), 13);
    assert!(Guard::new(Mode::Observe, f32::NAN, 1, 1).is_err());
}

#[test]
fn full_offline_simulation_is_reproducible() {
    let run = |seed| {
        let mut s = kelp_server::devtools::simulate(8, 600, seed).unwrap();
        s.tick_micros.clear();
        s
    };
    let first = run(3);
    assert_eq!(first, run(3));
    assert_ne!(first.fingerprint, run(4).fingerprint);
    let exercised = [
        first.blocks_broken,
        first.quests_completed,
        first.crafted,
        first.commands,
        first.dialogs,
        first.messages,
        first.rejected,
    ];
    assert!(exercised.iter().all(|n| *n > 0), "{exercised:?}");
}

#[test]
fn trades_need_agreement_on_the_same_offer() {
    let catalog = testing::items();
    let (mut e, a) = economy();
    let b = e
        .create_container(|id| {
            Ok(Container::new(id, ContainerKind::Backpack, 10)?.owned_by(account(2)))
        })
        .unwrap();
    for (who, bag, stock) in [
        (1, a, Bundle::default().item(item(10), 20)),
        (2, b, Bundle::default().money(&pearl(), 50)),
    ] {
        let tx = TransactionBuilder::new(&format!("stock{who}"), "test")
            .unwrap()
            .reward(account(who), bag, &stock);
        e.execute(&catalog, tx, 0).unwrap();
    }
    let mut t = Trade::new("t1", (account(1), a), (account(2), b)).unwrap();
    let rocks = |n| Bundle::default().item(item(10), n);
    let price = |n| Bundle::default().money(&pearl(), n);
    t.offer(account(1), rocks(20)).unwrap();
    let shown = t.offer(account(2), price(50)).unwrap();
    assert!(!t.accept(account(2), shown).unwrap());
    assert!(t.settle().is_err(), "one side has not accepted");
    // Changing the offer withdraws the acceptance of both sides.
    let changed = t.offer(account(1), rocks(1)).unwrap();
    assert!(t.accept(account(1), shown).is_err(), "outdated offer");
    assert!(!t.accept(account(1), changed).unwrap());
    assert!(t.settle().is_err());
    assert!(t.accept(account(3), changed).is_err(), "not a participant");
    assert!(t.offer(account(3), rocks(1)).is_err());
    let agreed = t.offer(account(1), rocks(5)).unwrap();
    t.accept(account(1), agreed).unwrap();
    assert!(t.accept(account(2), agreed).unwrap());
    let first = e.execute(&catalog, t.settle().unwrap(), 1).unwrap();
    // Settling again after a lost reply repeats the receipt.
    assert_eq!(e.execute(&catalog, t.settle().unwrap(), 2).unwrap(), first);
    let count = |e: &Economy, bag| e.containers().get(bag).unwrap().count(item(10));
    assert_eq!((count(&e, a), count(&e, b)), (15, 5));
    assert_eq!(
        (
            e.balance(account(1), &pearl()),
            e.balance(account(2), &pearl())
        ),
        (50, 0)
    );
    // Value that disappeared after accepting fails the whole trade.
    let mut t = Trade::new("t2", (account(1), a), (account(2), b)).unwrap();
    t.offer(account(1), rocks(15)).unwrap();
    let v = t.offer(account(2), price(1)).unwrap();
    t.accept(account(1), v).unwrap();
    t.accept(account(2), v).unwrap();
    assert!(e.execute(&catalog, t.settle().unwrap(), 3).is_err());
    assert_eq!((count(&e, a), count(&e, b)), (15, 5));
    assert!(Trade::new("t3", (account(1), a), (account(1), b)).is_err());
    assert!(e.reconcile_items().is_empty() && e.wallets().reconcile().is_empty());
}

#[test]
fn item_behaviours_pick_the_most_specific_and_enforce_rules() {
    use kelp_server::items::ItemCategory;
    let catalog = testing::items();
    let (mut e, bag) = economy();
    let stock = Bundle::default()
        .item(item(testing::PICKAXE), 1)
        .item(item(testing::KELP_WRAP), 2)
        .item(item(testing::DRIFTWOOD), 1);
    let tx = TransactionBuilder::new("stock", "test")
        .unwrap()
        .reward(account(1), bag, &stock);
    e.execute(&catalog, tx, 0).unwrap();
    let mut all: ItemBehaviors<u32, &'static str> = ItemBehaviors::default();
    let slug = |id| ItemMatch::Slug(catalog.require(item(id)).unwrap().slug.clone());
    all.on(ItemMatch::Category(ItemCategory::Tool), 0, |_, _, _| {
        Ok("tool")
    })
    .unwrap();
    all.on_tile(ItemMatch::Tag("pickaxe".into()), 500, |hits, _, u| {
        if u.target == Some(TilePos::new(0, 0)) {
            return Err(ComfortError::conflict("too hard"));
        }
        *hits += 1;
        Ok("dig")
    })
    .unwrap();
    all.on(slug(testing::KELP_WRAP), 1000, |_, _, _| Ok("eat"))
        .unwrap();
    assert!(all
        .on(slug(testing::KELP_WRAP), 0, |_, _, _| Ok(""))
        .is_err());
    let held = e.containers().get(bag).unwrap();
    let mut hits = 0;
    let mut attempt = |who, id, target: Option<(i32, i32)>, now| {
        let u = ItemUse {
            player: player(who),
            account: account(who),
            bag: held,
            item: item(id),
            target: target.map(|(x, y)| TilePos::new(x, y)),
            now,
            authorize: &|_| false,
        };
        all.use_item(&mut hits, &catalog, &u)
            .map_err(|e| e.message().to_owned())
    };
    let pick = testing::PICKAXE;
    assert_eq!(attempt(1, pick, None, 0), Err("choose a tile".into()));
    // A failed use costs no cooldown.
    assert_eq!(attempt(1, pick, Some((0, 0)), 0), Err("too hard".into()));
    assert_eq!(attempt(1, pick, Some((1, 0)), 0), Ok("dig"));
    assert!(attempt(1, pick, Some((1, 0)), 499).is_err());
    assert_eq!(attempt(1, pick, Some((1, 0)), 500), Ok("dig"));
    assert_eq!(attempt(1, testing::KELP_WRAP, None, 0), Ok("eat"));
    assert!(attempt(1, testing::DRIFTWOOD, None, 0).is_err(), "no use");
    assert!(attempt(1, testing::KELP_SEED, None, 0).is_err(), "not held");
    assert!(
        attempt(2, pick, Some((1, 0)), 0).is_err(),
        "someone else's bag"
    );
    assert_eq!(hits, 2);
}
