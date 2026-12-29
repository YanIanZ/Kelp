# Developer handbook

How to build gameplay on the Kelp foundation. Every Rust block below is compiled
and executed by `cargo test --doc`, so the examples cannot go stale. They use the
fixtures in `kelp_server::testing`, which are not production content.

Rules that apply everywhere:

- Errors are `ComfortError`. Match on `kind()`, never on the text.
- Time is an argument in milliseconds. Only the outermost layer reads a clock.
- Randomness comes from a `Seed`. Use `seed.derive("label")` per subsystem.
- Prepare, store, publish: check a change, make it durable, then show it.
- Client data may select something the server offered. It never supplies prices,
  owners, permissions or positions.

## Create a dialog

Module `dialogs`. `build` rejects duplicate names, broken ranges, unknown
selections and oversized layouts. Mistakes therefore surface in a test, not in
front of a player.

```rust
use kelp_server::dialogs::render::{Renderer, TextRenderer};
use kelp_server::dialogs::{Choice, ChoiceStyle, Dialog, DialogBuilder, NoticeKind};

// A reusable fragment is a function.
fn footer(dialog: DialogBuilder) -> DialogBuilder {
    dialog.divider().close_button("Close")
}

let first_visit = true;
let sizes = vec![Choice::new("small", "Small"), Choice::new("large", "Large")];
let dialog = Dialog::new("garden.plant")
    .title("Plant kelp")
    .when(first_visit, |d| d.notice(NoticeKind::Info, "Seeds need solid ground."))
    .number("count", "Seeds", 1, 1, 20)
    .choice("size", "Plot", ChoiceStyle::Radio, sizes, Some("small"))
    .row(|r| r.confirm_button("plant", "Plant").action_button("help", "Help"))
    .include(footer)
    .build()?;
println!("{}", TextRenderer.render(&dialog, "preview")?);
# Ok::<(), kelp_server::base::ComfortError>(())
```

Renderers: `TextRenderer`, `HtmlRenderer` and `JsonRenderer` support every
component. `NativeRenderer` emits only client commands that Kelp already uses and
returns an error for images, toggles, choices, passwords and multiline text. To
add a component, extend `Component`, `validate.rs` and each renderer. The compiler
lists the places.

## Handle a dialog response

`DialogSessions<S>` keeps `S`, your server-side context, away from the client. A
token is valid for one session, one showing and one accepted answer.

```rust
use kelp_server::dialogs::{Dialog, DialogRegistry, DialogResponse, DialogRouter, DialogSessions, Next};
use kelp_server::testing::session;

struct Quote { price: u64 }
# impl Clone for Quote { fn clone(&self) -> Self { Quote { price: self.price } } }
#[derive(Default)]
struct Shop { income: u64 }

let mut router = DialogRouter::<Shop, Quote>::default();
router.on("shop.buy", "buy", |shop, answer| {
    // The price is the one that was quoted, whatever the client sent.
    shop.income += answer.state.price * answer.values.number("count")? as u64;
    Ok(Next::Close)
})?;

let dialog = Dialog::new("shop.buy").title("Buy").number("count", "Count", 1, 1, 9).button("buy", "Buy").build()?;
let mut sessions = DialogSessions::new(120_000);
sessions.open(session(1), dialog, Quote { price: 25 }, 0);

// Usually produced by dialogs::render::parse_response.
let token = sessions.current(session(1)).unwrap().1.to_owned();
let answer = DialogResponse { token, action: Some("buy".into()), fields: [("count".into(), "3".into())].into() };

let (registry, mut shop) = (DialogRegistry::default(), Shop::default());
let may = |_: &kelp_server::base::PermissionId| true;
router.dispatch(&mut sessions, &registry, &mut shop, session(1), &answer, 500, may).unwrap();
assert_eq!(shop.income, 75);
// The same answer again is stale.
assert!(router.dispatch(&mut sessions, &registry, &mut shop, session(1), &answer, 501, may).is_err());
# Ok::<(), kelp_server::base::ComfortError>(())
```

For work that takes time, call `respond`, do the work, then call `finish` or
`fail`. `finish` returns an error if the player left meanwhile. Use
`Submission::idempotency_key` for the transaction. Call `close` on disconnect and
`expire` once per second. Tests: `tests/dialogs.rs`.

## Register an item

Module `items`. A catalog is immutable and validated as a whole. JSON documents
use the same definitions, and `dev item-validate --in FILE` checks them.

```rust
use kelp_server::items::{EquipSlot, ItemBuilder, ItemCatalog, Rarity};

let catalog = ItemCatalog::new([
    ItemBuilder::new(40, "coral-block", "Coral Block").solid_block(5).build()?,
    ItemBuilder::new(41, "tide-hat", "Tide Hat").clothing(EquipSlot::Head).rarity(Rarity::Rare).build()?,
])
.map_err(|issues| kelp_server::base::ComfortError::validation(format!("{issues:?}")))?;
assert_eq!(catalog.search("tide")[0].id.get(), 41);
# Ok::<(), kelp_server::base::ComfortError>(())
```

## Generate a world

Module `worlds::generation`. The same seed, configuration and
`GENERATOR_VERSION` give the same tiles on every platform. Frozen hashes in
`tests/worlds.rs` guard this. If you change output on purpose, increase the
version and update the hashes.

```rust
use kelp_server::base::{ComfortResult, TileId, TilePos};
use kelp_server::worlds::generation::{GenerationContext, GenerationStage, TerrainPreset, WorldGenerator};
use kelp_server::worlds::Tile;

// Extra stages run after decoration and before the spawn is chosen.
struct Lanterns;
impl GenerationStage for Lanterns {
    fn name(&self) -> &'static str { "lanterns" }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        for x in (5..ctx.width()).step_by(20) {
            let above = TilePos::new(x, ctx.surface[x as usize] - 1);
            if ctx.get(above) == Tile::AIR { ctx.put(above, Tile::decor(TileId(1031))); }
        }
        Ok(())
    }
}

let made = WorldGenerator::new()
    .world("LAGOON").seed(12345).dimensions(100, 60)
    .terrain(TerrainPreset::Islands).enable_all()
    .stage(Lanterns)
    .generate()?;
println!("{:#?}", made.report);
# Ok::<(), kelp_server::base::ComfortError>(())
```

`dev world-preview --preset islands --seed 5` writes a PNG. For full control pass
a `GenerationConfig`, which is plain data and can be stored as JSON.

## Edit a world region

Module `worlds::editing` for tools, `World::begin` for gameplay. Rights are
checked for every tile when the change is committed.

```rust
use kelp_server::base::{Dimensions, TileId, TilePos, TileRect, WorldId};
use kelp_server::worlds::editing::{Editor, Mask, Shape};
use kelp_server::worlds::{Authority, Stamp, Tile, World};

let mut world = World::new(WorldId::parse("BUILD")?, Dimensions::new(60, 40)?);
let mut editor = Editor::new(Authority::Server, 2_000);
let wall = Tile::solid(TileId(10));
let house = TileRect::new(TilePos::new(5, 5), 8, 6);
editor.draw(&mut world, Shape::Rectangle { rect: house, filled: false }, wall, &Mask::default(), 0)?;
let copy = Stamp::copy(world.grid(), house)?.mirrored();
let change = editor.paste(&mut world, &copy, TilePos::new(20, 5), 0)?;
assert_eq!(change.tiles.len(), 24); // Replicate change.tiles to clients.
editor.undo(&mut world, 0)?;
assert_eq!(world.tile(TilePos::new(20, 5)), Some(Tile::AIR));
# Ok::<(), kelp_server::base::ComfortError>(())
```

## Create an inventory and transfer items

Module `inventory`. Containers are created and changed through `Economy`, so that
each change has one place where it becomes durable. A transaction that only moves
items needs no receipt. `prepare_items` refuses one that creates or destroys any.

```rust
use kelp_server::economy::{Bundle, Economy, TransactionBuilder};
use kelp_server::inventory::{Container, ContainerKind};
use kelp_server::testing::{account, currencies, item, items};

let (catalog, mut economy) = (items(), Economy::new(currencies()));
let mut make = |kind| economy.create_container(|id| Ok(Container::new(id, kind, 20)?.owned_by(account(1))));
let (bag, chest) = (make(ContainerKind::Backpack)?, make(ContainerKind::Chest)?);

let rock = item(10);
let gift = TransactionBuilder::new("gift:1", "starter kit")?.reward(account(1), bag, &Bundle::default().item(rock, 30));
economy.execute(&catalog, gift, 0)?;

let mut tx = economy.containers().begin();
tx.transfer(economy.containers(), &catalog, bag, chest, rock, 12)?;
tx.sort(economy.containers(), &catalog, bag)?;
let prepared = economy.prepare_items(tx)?; // Nothing has changed yet.
economy.commit(prepared)?;
assert_eq!(economy.containers().get(chest)?.count(rock), 12);
# Ok::<(), kelp_server::base::ComfortError>(())
```

## Create a transaction

Module `economy`. Money and items move together or not at all. Amounts are
integers in minor units. The key makes retries safe: derive it from what caused
the transaction, such as a dialog token.

```rust
use kelp_server::economy::{Economy, TransactionBuilder};
use kelp_server::testing::{account, currencies, items, pearl};

let (catalog, mut economy) = (items(), Economy::new(currencies()));
economy.execute(&catalog, TransactionBuilder::new("open", "test")?.deposit(account(1), &pearl(), 100), 0)?;
let pay = TransactionBuilder::new("pay:77", "lesson")?.pay(account(1), account(2), &pearl(), 40);
let receipt = economy.execute(&catalog, pay.clone(), 1)?;
assert_eq!(economy.execute(&catalog, pay, 2)?, receipt); // Not paid twice.
economy.refund(&catalog, receipt.id, 3)?;
assert_eq!(economy.balance(account(1), &pearl()), 100);
# Ok::<(), kelp_server::base::ComfortError>(())
```

## Register a command

Module `commands`. Handlers receive values that are already parsed and in range.
A command the player may not use answers exactly like one that does not exist.

```rust
use kelp_server::commands::{Actor, Argument, Command, Commands, Environment, NoDirectory};

#[derive(Default)]
struct Game { tide: i64 }
let mut commands: Commands<Game> = Commands::new(1024);
commands.register(
    Command::new("tide", "Control the tide").subcommand(
        Command::new("set", "Set the level")
            .argument(Argument::integer("level", 0, 10))
            .cooldown(5_000)
            .run(|game: &mut Game, call| {
                game.tide = call.integer("level")?;
                Ok(format!("Tide is now {}.", game.tide).into())
            }),
    ),
)?;
let mut game = Game::default();
let env = Environment { directory: &NoDirectory, authorize: &|_, _| true, now: 0 };
assert_eq!(commands.execute(&mut game, &env, Actor::Console, "/tide set 7")?.plain(), "Tide is now 7.");
assert!(commands.execute(&mut game, &env, Actor::Console, "/tide set 11").is_err());
# Ok::<(), kelp_server::base::ComfortError>(())
```

## Check permissions

Module `permissions`. Denies win over allows. Check when changing state, not when
showing the button.

```rust
use kelp_server::base::{DefId, PermissionId};
use kelp_server::permissions::{Grant, Permissions, Role, Scope};
use kelp_server::testing::account;

let mut permissions = Permissions::default();
let builder = DefId::parse("builder")?;
let grants = vec![Grant::allow("world.*")?, Grant::deny("world.delete")?];
permissions.define_role(builder.clone(), Role { grants, ..Role::default() })?;
permissions.assign_role(None, account(1), &builder, Some(60_000), 0)?; // For a minute.
let edit = PermissionId::parse("world.edit")?;
permissions.require(account(1), &edit, &Scope::Global, 59_999)?;
assert!(permissions.require(account(1), &edit, &Scope::Global, 60_000).is_err());
# Ok::<(), kelp_server::base::ComfortError>(())
```

World and region sharing is separate: see `AccessList` and `World::check_build`.

## Send a message

Module `messages`. An `Audience` selects recipients and `Outbox` keeps a bounded
queue for each. A transport adapter drains it.

```rust
use kelp_server::base::ContainerId;
use kelp_server::messages::{Audience, Message, Outbox};
use kelp_server::permissions::Permissions;
use kelp_server::players::{PlayerManager, PlayerSnapshot};
use kelp_server::testing::{account, session};

let mut players = PlayerManager::new(30_000);
let [bag, worn] = [1, 2].map(|n| ContainerId::new(n).unwrap());
let kai = players.connect(session(1), PlayerSnapshot::new(account(1), "Kai", bag, worn, 0)?)?;
let mut outbox = Outbox::new(64, 5, 1_000)?;
let storm = Message::announcement("A storm is coming").expires_at(10_000).dedupe("storm");
outbox.send(&Audience::All, &storm, players.recipients(), &Permissions::default(), 0);
assert_eq!(outbox.drain(kai, 10, 0).len(), 1);
# Ok::<(), kelp_server::base::ComfortError>(())
```

## Schedule an event

Module `events`. `Schedule` stores data, not closures, for ticks or milliseconds.
`EventBus` informs handlers of committed facts. A handler cannot undo the change
and starts its own transaction if it wants to react.

```rust
use kelp_server::base::WorldId;
use kelp_server::events::{DomainEvent, EventBus, EventKind, Schedule};

let mut schedule = Schedule::new(1_000);
schedule.every(0, 20, "autosave")?;
let mut bus: EventBus<u32> = EventBus::new(1_000);
bus.on(EventKind::WorldLoaded, 0, |loaded, _event, _publish| { *loaded += 1; Ok(()) });

let mut loaded = 0;
for tick in 0..=60 {
    for (_task, name) in schedule.run(tick, 100) {
        assert_eq!(name, "autosave");
        bus.publish(DomainEvent::WorldLoaded { world: WorldId::parse("REEF")? })?;
    }
    bus.dispatch(&mut loaded, 100);
}
assert_eq!(loaded, 3);
# Ok::<(), kelp_server::base::ComfortError>(())
```

## Register a recipe, NPC and quest

Module `gameplay`. Definitions are data. `ContentPack` loads them from JSON and
`check` finds dangling references and quests that can never be unlocked.

```rust
use kelp_server::economy::Bundle;
use kelp_server::gameplay::{ContentPack, DialogueTreeBuilder, Goal, NpcBuilder, QuestBuilder, RecipeBuilder};
use kelp_server::testing::{def, item, items, pearl, DRIFTWOOD};

let pack = ContentPack {
    recipes: vec![RecipeBuilder::new("raft")
        .cost(Bundle::default().item(item(DRIFTWOOD), 8))
        .output(Bundle::default().item(item(1030), 1))
        .station("workbench")
        .build()?],
    quests: vec![QuestBuilder::new("clear-path", "Clear the Path")
        .objective("rock", "Break 10 rock", Goal::Break(item(10)), 10)
        .reward(Bundle::default().money(&pearl(), 50))
        .build()?],
    dialogues: vec![DialogueTreeBuilder::new("keeper")
        .say("hello", "Rocks block the harbor.")
        .act("I will help.", "start:clear-path")
        .build()?],
    npcs: vec![NpcBuilder::new("keeper", "Harbor Keeper").dialogue(def("keeper")).quest(def("clear-path")).build()?],
    ..ContentPack::default()
};
assert!(pack.check(&items()).is_empty());
# Ok::<(), kelp_server::base::ComfortError>(())
```

`Recipe::craft` and `QuestLog::claim` return a `TransactionBuilder`. Execute it to
make the exchange happen. `src/devtools/simulation.rs` shows the complete loop of
NPC, quest, digging, crafting and payment.

## Save and restore state

Module `storage`, on any Comfort `KeyValueStore`. `Repository::commit` writes a
journal entry before the change becomes visible. `checkpoint` shortens recovery.

```rust
use comfort::prelude::WalStorage;
use kelp_server::economy::TransactionBuilder;
use kelp_server::storage::{Repository, Version};
use kelp_server::testing::{account, currencies, items, pearl};
use kelp_server::worlds::generation::WorldGenerator;

# tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
let store = WalStorage::in_memory(); // WalStorage::open_wal(path) on a server.
let repository = Repository::new(&store);
let catalog = items();

let mut economy = repository.load_economy(currencies(), &catalog).await?;
let deposit = TransactionBuilder::new("open", "test")?.deposit(account(1), &pearl(), 9);
let prepared = economy.prepare(&catalog, deposit, 0)?;
repository.commit(&mut economy, prepared).await?;
assert_eq!(repository.load_economy(currencies(), &catalog).await?, economy);

let mut world = WorldGenerator::new().world("HOME").generate()?.world;
let version = repository.save_world(&world, Version::NEW).await?;
world.mark_saved(); // Later save_world_delta calls store changed chunks only.
let (loaded, same) = repository.load_world(world.id()).await?.unwrap();
assert!(loaded == world && same == version);
# Ok::<(), kelp_server::base::ComfortError>(()) }).unwrap();
```

Worlds and the economy commit separately. When one action touches both, choose the
order that can lose but never duplicate: see `gameplay::harvest`.

## Optional terrain features

Features are part of the configuration and off by default, so existing seeds keep
their worlds.

```rust
use kelp_server::base::Dimensions;
use kelp_server::testing;
use kelp_server::worlds::generation::{GenerationConfig, TerrainPreset};
use kelp_server::worlds::survey::find_seed;

let size = Dimensions::new(120, 80)?;
let mut config = GenerationConfig::preset(TerrainPreset::Forest, size);
config.features = testing::features(); // Dungeon, strata, sky islands, cave decoration.
let (seed, made) = find_seed(&config, 1, 50, |s| s.reachable > 60)?;
assert_eq!(made.world.origin().unwrap().0 .0, seed);
# Ok::<(), kelp_server::base::ComfortError>(())
```

## Conditions between inputs

```rust
use kelp_server::dialogs::{render::native_issues, Dialog, Rule};

let dialog = Dialog::new("shop.price")
    .title("Set price")
    .number("low", "Lowest", 1, 1, 100)
    .number("high", "Highest", 10, 1, 100)
    .rule(Rule::at_most("low", "high"))
    .button("save", "Save")
    .build()?;
assert!(native_issues(&dialog).is_empty()); // Works on a native client.
# Ok::<(), kelp_server::base::ComfortError>(())
```

## Tools

`cargo run -- dev` lists them. They need no client, account or network.
