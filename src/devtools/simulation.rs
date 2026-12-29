//! Complete gameplay loop without a network or client. Every action goes through
//! the same public APIs and checks a server would use.
use crate::base::geometry::Bounds;
use crate::base::*;
use crate::commands::{Actor, Argument, ArgumentKind, Command, Commands, Directory, Environment};
use crate::dialogs::{DialogResponse, DialogSessions, Next, Outcome};
use crate::economy::{Bundle, Economy, TransactionBuilder};
use crate::entities::{step, MoveInput, PhysicsConfig};
use crate::events::{DomainEvent, EventBus};
use crate::gameplay::*;
use crate::inventory::{Container, ContainerKind};
use crate::items::ItemCatalog;
use crate::messages::{Audience, Message, Outbox};
use crate::permissions::{Access, Permissions, Scope};
use crate::players::{Location, PlayerManager, PlayerSnapshot};
use crate::security::{audit_economy, Guard, Mode};
use crate::testing;
use crate::worlds::generation::WorldGenerator;
use crate::worlds::{Authority, Tile, World};
use comfort::prelude::Aabb2D;
use std::collections::BTreeMap;

struct Avatar {
    body: Aabb2D,
    velocity: Vec2,
    bag: ContainerId,
    heading: f32,
    /// Block being worked on.
    target: Option<TilePos>,
}

/// Game state that commands and event handlers can reach.
struct Game {
    items: ItemCatalog,
    content: ContentPack,
    economy: Economy,
    players: PlayerManager,
    permissions: Permissions,
    quests: BTreeMap<PlayerId, QuestLog>,
    outbox: Outbox,
    now: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub blocks_broken: usize,
    pub quests_completed: usize,
    pub crafted: usize,
    pub commands: usize,
    pub dialogs: usize,
    pub messages: usize,
    pub rejected: usize,
    pub events: Vec<String>,
    pub tick_micros: Vec<u64>,
    /// Covers terrain, balances and items, but no timings.
    pub fingerprint: u64,
}

pub fn simulate(count: u64, ticks: u64, seed: u64) -> ComfortResult<Summary> {
    let mut world = WorldGenerator::new()
        .world("SIM")
        .seed(seed)
        .enable_all()
        .generate()?
        .world;
    world.update_access(|a| {
        a.public = Access::Build;
        Ok(())
    })?;
    let mut game = Game {
        items: testing::items(),
        content: testing::content()?,
        economy: Economy::new(testing::currencies()),
        players: PlayerManager::new(5_000),
        permissions: Permissions::default(),
        quests: BTreeMap::new(),
        outbox: Outbox::new(32, 5, 1000)?,
        now: 0,
    };
    let mut guard = Guard::new(Mode::Enforce, 4.0, 4, 100)?;
    let mut bus: EventBus<Game> = EventBus::new(4096);
    let mut commands = commands()?;
    let mut dialogs: DialogSessions<DefId> = DialogSessions::new(60_000);
    let mut interactions = Interactions::default();
    for block in ["soil", "meadow-turf", "rock"] {
        interactions.register(
            InteractionBuilder::new(&format!("dig-{block}"), block, Trigger::Activate)
                .access(Access::Build)
                .build()?,
        )?;
    }
    let mut summary = Summary::default();

    // Quest progress reacts to committed events only.
    bus.on(None, 0, |game: &mut Game, event, out| {
        let quests = game.content.quests.clone();
        for (player, log) in &mut game.quests {
            for quest in &quests {
                out.extend(log.observe(quest, *player, event, game.now));
            }
        }
        if let DomainEvent::QuestCompleted { player, quest } = event {
            game.claim(*player, quest)?;
        }
        Ok(())
    });

    let mut avatars: BTreeMap<PlayerId, Avatar> = BTreeMap::new();
    let spawn = world.spawn();
    for n in 1..=count {
        let account = testing::account(n);
        let bag = game.economy.create_container(|id| {
            Ok(Container::new(id, ContainerKind::Backpack, 24)?.owned_by(account))
        })?;
        let worn = game
            .economy
            .create_container(|id| Ok(Container::equipment(id, account)))?;
        let record = PlayerSnapshot::new(account, &format!("Diver{n}"), bag, worn, 0)?;
        let player = game.players.connect(testing::session(n), record)?;
        let gift = Bundle::default()
            .item(testing::item(testing::PICKAXE), 1)
            .item(testing::item(testing::DRIFTWOOD), 6)
            .money(&testing::pearl(), 50);
        game.economy.execute(
            &game.items,
            TransactionBuilder::new(&format!("welcome:{n}"), "welcome")?
                .reward(account, bag, &gift),
            0,
        )?;
        let body = Aabb2D::new(spawn.x as f32 + 0.1, spawn.y as f32 + 1.0 - 1.8, 0.8, 1.8)?;
        game.players.relocate(
            player,
            Some(Location {
                world: world.id().clone(),
                position: body.center(),
            }),
        )?;
        avatars.insert(
            player,
            Avatar {
                body,
                velocity: Vec2::ZERO,
                bag,
                heading: if n % 2 == 0 { 1.0 } else { -1.0 },
                target: None,
            },
        );
        game.quests.insert(player, QuestLog::default());
        bus.publish(DomainEvent::PlayerConnected { player })?;
        // Accept a quest by talking to an NPC.
        let npc = game.content.npcs[0].clone();
        let tree = game.content.dialogues[0].clone();
        let session = testing::session(n);
        dialogs.open(
            session,
            npc.dialog(&tree, &tree.start, &Default::default())?,
            npc.id.clone(),
            0,
        );
        let token = dialogs
            .current(session)
            .map(|c| c.1.to_owned())
            .unwrap_or_default();
        let answer = DialogResponse {
            token,
            action: Some("choice.0".into()),
            fields: BTreeMap::new(),
        };
        if let Ok(Outcome::Submitted(s)) = dialogs.respond(session, &answer, 0, |_| true) {
            let action = tree
                .choose(&tree.start, &s.action, &Default::default())?
                .action
                .clone()
                .unwrap_or_default();
            if let Some(id) = action.strip_prefix("start:") {
                let quest = game.quest(&DefId::parse(id)?)?.clone();
                game.quests.entry(player).or_default().start(&quest, 0)?;
            }
            dialogs.finish(&s, Next::Close, 0)?;
            summary.dialogs += 1;
        }
        // A replayed answer must be refused.
        summary.rejected += usize::from(dialogs.respond(session, &answer, 0, |_| true).is_err());
    }

    let mut rng = Seed(seed).derive("simulation").rng();
    let physics = PhysicsConfig::default();
    for tick in 1..=ticks {
        let started = std::time::Instant::now();
        game.now = tick * 50;
        let ids: Vec<_> = avatars.keys().copied().collect();
        for player in ids {
            let Some(avatar) = avatars.get_mut(&player) else {
                continue;
            };
            if rng.below(60) == 0 {
                avatar.heading = -avatar.heading;
            }
            let input = MoveInput {
                walk: if avatar.target.is_some() {
                    0.0
                } else {
                    avatar.heading
                },
                jump: rng.below(12) == 0,
                ..MoveInput::default()
            };
            step(
                world.grid(),
                &physics,
                &mut avatar.body,
                &mut avatar.velocity,
                input,
                0.05,
            )?;
            game.players.teleport(player, avatar.body.center())?;
            if rng.below(3) == 0 {
                // A new target is sometimes out of reach, which must be rejected.
                let near = avatar.body.center().tile();
                let target = avatar
                    .target
                    .unwrap_or_else(|| near.offset(rng.range(-5..=5), rng.range(0..=2)));
                match dig(
                    &mut game,
                    &mut world,
                    &mut guard,
                    &interactions,
                    player,
                    avatar.body.center(),
                    avatar.bag,
                    target,
                ) {
                    Ok(Some(event)) => {
                        avatar.target = None;
                        summary.blocks_broken += 1;
                        bus.publish(event)?;
                    }
                    Ok(None) => avatar.target = Some(target),
                    Err(_) => {
                        avatar.target = None;
                        summary.rejected += 1;
                    }
                }
            }
            if rng.below(200) == 0 {
                let account = game.players.get(player)?.account();
                let recipe = game.content.recipes[0].clone();
                let tx = recipe.craft(
                    &format!("craft:{}:{tick}", account.get()),
                    account,
                    avatar.bag,
                    1,
                    1,
                    &[],
                )?;
                summary.crafted +=
                    usize::from(game.economy.execute(&game.items, tx, game.now).is_ok());
            }
            if rng.below(100) == 0 {
                let account = game.players.get(player)?.account();
                let other = 1 + rng.below(count);
                let line = format!("/pay Diver{other} {}", rng.below(20));
                summary.commands += usize::from(
                    game.command(&mut commands, Actor::Player { player, account }, &line)
                        .is_ok(),
                );
            }
        }
        let dispatched = bus.dispatch(&mut game, 1024);
        if dispatched.errors > 0 {
            return Err(ComfortError::internal(format!(
                "event handler failed: {:?}",
                bus.trace().iter().next_back()
            )));
        }
        for player in avatars.keys() {
            summary.messages += game.outbox.drain(*player, 8, game.now).len();
        }
        summary
            .tick_micros
            .push(started.elapsed().as_micros() as u64);
        summary.events = bus
            .trace()
            .iter()
            .map(|r| {
                format!(
                    "{} depth {} {:?} handled by {}",
                    r.id, r.depth, r.kind, r.handled
                )
            })
            .collect();
    }

    let problems = audit_economy(&game.economy, &game.items);
    if !problems.is_empty() {
        return Err(ComfortError::internal(problems.join(", ")));
    }
    let pick = |q: &Quest| {
        game.quests
            .values()
            .filter(|l| l.status(q, game.now) == QuestStatus::Claimed)
            .count()
    };
    summary.quests_completed = game.content.quests.iter().map(pick).sum();
    let state =
        serde_json::to_vec(&game.economy).map_err(|e| ComfortError::internal(e.to_string()))?;
    summary.fingerprint = num::fnv1a(&state) ^ world.terrain_hash();
    Ok(summary)
}

#[allow(clippy::too_many_arguments)]
/// Server-side path of a client request to break the block at `at`.
fn dig(
    game: &mut Game,
    world: &mut World,
    guard: &mut Guard,
    interactions: &Interactions,
    player: PlayerId,
    from: Vec2,
    bag: ContainerId,
    at: TilePos,
) -> ComfortResult<Option<DomainEvent>> {
    let account = game.players.get(player)?.account();
    guard.check_tile_action(world, account, from, at, game.now)?;
    let held = game.items.get(testing::item(testing::PICKAXE));
    let scope = Scope::World(world.id().clone());
    let attempt = Attempt {
        account,
        from,
        at,
        trigger: Trigger::Activate,
        held,
        authorize: &|p| {
            game.permissions
                .inspect(account, p, &scope, game.now)
                .allowed()
        },
    };
    interactions.resolve(world, &game.items, &attempt)?;
    let tile = world
        .tile(at)
        .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
    let block = game
        .items
        .block(tile.fg)
        .ok_or_else(|| ComfortError::not_found("block"))?;
    let hits = block.block.as_ref().map_or(0, |b| b.hits);
    let broken = tile.damage + 1 >= hits;
    let mut tx = world.begin(1);
    let next = if broken {
        Tile::AIR.with_bg(tile.bg)
    } else {
        tile.with_damage(tile.damage + 1)
    };
    tx.set(world, at, next)?;
    if !broken {
        world.commit(tx, Authority::Player(account))?;
        return Ok(None);
    }
    let item = block.id;
    // The drop must fit before the block disappears.
    let key = format!("dig:{}:{},{}:{}", world.id(), at.x, at.y, world.revision());
    let drop = TransactionBuilder::new(&key, "dig")?.reward(
        account,
        bag,
        &Bundle::default().item(item, 1),
    );
    let prepared = game.economy.prepare(&game.items, drop, game.now)?;
    world.commit(tx, Authority::Player(account))?;
    game.economy.commit(prepared)?;
    Ok(Some(DomainEvent::BlockBroken {
        player,
        world: world.id().clone(),
        pos: at,
        item,
    }))
}

impl Game {
    fn quest(&self, id: &DefId) -> ComfortResult<&Quest> {
        self.content
            .quests
            .iter()
            .find(|q| q.id == *id)
            .ok_or_else(|| ComfortError::not_found("quest"))
    }
    fn claim(&mut self, player: PlayerId, id: &DefId) -> ComfortResult<()> {
        let quest = self.quest(id)?.clone();
        let who = self.players.get(player)?;
        let (account, bag) = (who.account(), who.data().backpack);
        let log = self.quests.entry(player).or_default();
        if let Some(tx) = log.claim(&quest, account, bag, self.now)? {
            self.economy.execute(&self.items, tx, self.now)?;
        }
        log.mark_claimed(&quest, self.now)?;
        let text = Message::success(format!("Quest complete: {}", quest.name));
        self.outbox.send(
            &Audience::Player(player),
            &text,
            self.players.recipients(),
            &self.permissions,
            self.now,
        );
        Ok(())
    }
    fn command(
        &mut self,
        commands: &mut Commands<Game>,
        actor: Actor,
        line: &str,
    ) -> ComfortResult<()> {
        // Name lookup borrows the game that the handler changes, so resolve on a copy.
        let names = Resolved(
            self.players
                .iter()
                .map(|p| (p.name().to_owned(), p.id()))
                .collect(),
        );
        let now = self.now;
        commands
            .execute(
                self,
                &Environment {
                    directory: &names,
                    authorize: &|_, _| false,
                    now,
                },
                actor,
                line,
            )
            .map(drop)
    }
}

struct Resolved(BTreeMap<String, PlayerId>);
impl Directory for Resolved {
    fn player(&self, name: &str) -> Option<PlayerId> {
        self.0.get(name).copied()
    }
    fn item(&self, _: &str) -> Option<ItemId> {
        None
    }
    fn suggest(&self, _: &ArgumentKind, _: &str) -> Vec<String> {
        Vec::new()
    }
}

fn commands() -> ComfortResult<Commands<Game>> {
    let mut all = Commands::new(256);
    all.register(
        Command::new("pay", "Send pearls to another player")
            .argument(Argument::player("to"))
            .argument(Argument::integer("amount", 1, 1_000_000))
            .run(|game: &mut Game, call| {
                let Actor::Player { player, account } = call.actor else {
                    return Err(ComfortError::validation("only players can pay"));
                };
                let to = game.players.get(call.player("to")?)?.account();
                let amount = num::convert(call.integer("amount")?)?;
                let key = format!("pay:{}:{}", account.get(), call.now);
                let tx = TransactionBuilder::new(&key, "player payment")?.pay(
                    account,
                    to,
                    &testing::pearl(),
                    amount,
                );
                game.economy.execute(&game.items, tx, call.now)?;
                let note = Message::notification(format!("You received {amount} pearls"));
                let target = Audience::Player(call.player("to")?).except([player]);
                game.outbox.send(
                    &target,
                    &note,
                    game.players.recipients(),
                    &game.permissions,
                    call.now,
                );
                Ok("Sent.".into())
            }),
    )?;
    Ok(all)
}
