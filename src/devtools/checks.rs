use super::args::Args;
use super::simulation;
use crate::base::*;
use crate::commands::{Actor, Argument, Command, Commands, Environment, NoDirectory};
use crate::dialogs::render::{Renderer, TextRenderer};
use crate::dialogs::{DialogResponse, DialogSessions, Next, Outcome, Rejection};
use crate::economy::{Bundle, Economy, TransactionBuilder};
use crate::inventory::{Container, ContainerKind, Containers, ItemStack};
use crate::permissions::{Grant, Permissions, Role, Scope};
use crate::storage::Repository;
use crate::testing;
use comfort::prelude::WalStorage;

fn ensure(ok: bool, what: &str) -> ComfortResult<()> {
    println!("{} {what}", if ok { "ok  " } else { "FAIL" });
    if ok {
        Ok(())
    } else {
        Err(ComfortError::internal(format!("check failed: {what}")))
    }
}

pub(super) fn dialog(_: &Args) -> ComfortResult<()> {
    let mut sessions = DialogSessions::new(1000);
    let who = testing::session(1);
    sessions.open(who, super::content::demo(true)?, 5u64, 0);
    let token = sessions
        .current(who)
        .map(|c| c.1.to_owned())
        .unwrap_or_default();
    let answer = |amount: &str, extra: Option<(&str, &str)>| DialogResponse {
        token: token.clone(),
        action: Some("buy".into()),
        fields: [("amount", amount), ("goods", "wrap"), ("gift", "1")]
            .into_iter()
            .chain(extra)
            .map(|(k, v)| (k.into(), v.into()))
            .collect(),
    };
    let mut go = |r: DialogResponse, who| sessions.respond(who, &r, 0, |_| true);
    ensure(
        matches!(
            go(answer("1", None), testing::session(2)),
            Err(Rejection::Stale)
        ),
        "another session's token is refused",
    )?;
    ensure(
        matches!(go(answer("21", None), who), Err(Rejection::Invalid(_))),
        "an amount above the limit is refused",
    )?;
    ensure(
        matches!(
            go(answer("1", Some(("price", "0"))), who),
            Err(Rejection::Invalid(_))
        ),
        "a smuggled price is refused",
    )?;
    let Ok(Outcome::Submitted(s)) = go(answer("3", None), who) else {
        return ensure(false, "a valid answer is accepted");
    };
    ensure(
        *s.state == 5 && s.values.number("amount")? == 3,
        "a valid answer is accepted with the server's price",
    )?;
    ensure(
        matches!(go(answer("3", None), who), Err(Rejection::Stale)),
        "a duplicate is refused",
    )?;
    sessions.finish(&s, Next::Stay, 0)?;
    println!(
        "\n{}",
        TextRenderer.render(
            sessions
                .current(who)
                .ok_or_else(|| ComfortError::internal("closed"))?
                .0,
            ""
        )?
    );
    Ok(())
}

pub(super) fn inventory(_: &Args) -> ComfortResult<()> {
    let catalog = testing::items();
    let mut all = Containers::default();
    let ids = [10, 5].map(|n| all.create(|id| Container::new(id, ContainerKind::Chest, n)));
    let ids = ids.into_iter().collect::<ComfortResult<Vec<_>>>()?;
    let kinds = [2, 10, testing::DRIFTWOOD].map(testing::item);
    let mut rng = Seed(1).rng();
    let mut expected = std::collections::BTreeMap::<ItemId, i64>::new();
    let mut accepted = 0;
    for _ in 0..20_000 {
        let mut tx = all.begin();
        let (a, b) = (ids[rng.below(2) as usize], ids[rng.below(2) as usize]);
        let (item, n) = (kinds[rng.below(3) as usize], rng.below(300) as u32);
        let done = match rng.below(4) {
            0 => tx.add(&all, &catalog, a, ItemStack::new(item, n)),
            1 => tx.remove(&all, a, item, n).map(drop),
            2 => tx.sort(&all, &catalog, a),
            _ => tx.transfer(&all, &catalog, a, b, item, n),
        };
        if done.is_ok() {
            accepted += 1;
            tx.net()
                .iter()
                .for_each(|(i, n)| *expected.entry(*i).or_default() += n);
            all.commit(tx)?;
        }
    }
    let exact = kinds.iter().all(|k| {
        all.iter().map(|c| c.count(*k)).sum::<u64>() as i64 == expected.get(k).copied().unwrap_or(0)
    });
    ensure(
        accepted > 1000,
        &format!("{accepted} of 20000 random operations were valid"),
    )?;
    ensure(
        exact && all.validate(&catalog).is_ok(),
        "contents equal recorded creation and destruction",
    )
}

fn market() -> ComfortResult<(Economy, ContainerId, ContainerId)> {
    let mut e = Economy::new(testing::currencies());
    let mut bag = |n| {
        e.create_container(|id| {
            Ok(Container::new(id, ContainerKind::Backpack, 8)?.owned_by(testing::account(n)))
        })
    };
    let (a, b) = (bag(1)?, bag(2)?);
    let start = Bundle::default()
        .money(&testing::pearl(), 100)
        .item(testing::item(10), 20);
    let tx = TransactionBuilder::new("start", "fixture")?.reward(testing::account(1), a, &start);
    e.execute(&testing::items(), tx, 0)?;
    Ok((e, a, b))
}

pub(super) fn economy(_: &Args) -> ComfortResult<()> {
    let catalog = testing::items();
    let (mut e, a, b) = market()?;
    let (one, two, pearl) = (testing::account(1), testing::account(2), testing::pearl());
    let sale = |key: &str, n| {
        TransactionBuilder::new(key, "sale").map(|t| {
            t.pay(one, two, &pearl, n)
                .move_items(a, b, testing::item(10), 5)
        })
    };
    let first = e.execute(&catalog, sale("s1", 30)?, 1)?;
    ensure(
        e.execute(&catalog, sale("s1", 30)?, 2)? == first && e.balance(one, &pearl) == 70,
        "a retry returns the first receipt",
    )?;
    ensure(
        e.execute(&catalog, sale("s1", 31)?, 2).is_err(),
        "a reused key with other content is refused",
    )?;
    let before = e.clone();
    ensure(
        e.execute(&catalog, sale("s2", 71)?, 3).is_err() && e == before,
        "an unaffordable exchange changes nothing",
    )?;
    e.refund(&catalog, first.id, 4)?;
    ensure(
        e.balance(one, &pearl) == 100,
        "a refund restores the balance",
    )?;
    ensure(
        crate::security::audit_economy(&e, &catalog).is_empty(),
        "the audit finds no problems",
    )
}

pub(super) fn command(args: &Args) -> ComfortResult<()> {
    let mut all: Commands<Vec<String>> = Commands::new(16);
    all.register(
        Command::new("note", "Record a note")
            .argument(Argument::integer("times", 1, 9))
            .argument(Argument::text("text").default("hello"))
            .example("2 low tide")
            .run(|log: &mut Vec<String>, call| {
                log.extend(
                    (0..call.integer("times")?)
                        .map(|_| call.text("text").unwrap_or_default().to_owned()),
                );
                Ok("Noted.".into())
            }),
    )?;
    let env = Environment {
        directory: &NoDirectory,
        authorize: &|_, _| false,
        now: 0,
    };
    let mut log = Vec::new();
    if let Some(line) = args.text("line")? {
        println!(
            "{}\n{log:?}",
            all.execute(&mut log, &env, Actor::Console, line)?.plain()
        );
        return Ok(());
    }
    all.help(&env, Actor::Console, "note")?
        .iter()
        .for_each(|l| println!("{l}"));
    all.execute(&mut log, &env, Actor::Console, "/note 2 low  tide")?;
    ensure(
        log == ["low  tide", "low  tide"],
        "typed arguments reach the handler",
    )?;
    for bad in ["note", "note 10", "note x", "note \"1", "other"] {
        ensure(
            all.execute(&mut log, &env, Actor::Console, bad).is_err(),
            &format!("'{bad}' is refused"),
        )?;
    }
    Ok(())
}

pub(super) fn permission(_: &Args) -> ComfortResult<()> {
    let mut p = Permissions::default();
    let builder = testing::def("builder");
    p.define_role(
        builder.clone(),
        Role {
            grants: vec![Grant::allow("world.*")?, Grant::deny("world.delete")?],
            ..Role::default()
        },
    )?;
    let who = testing::account(1);
    p.assign_role(None, who, &builder, Some(100), 0)?;
    let check = |p: &Permissions, name: &str, now| {
        Ok::<_, ComfortError>(p.inspect(who, &PermissionId::parse(name)?, &Scope::Global, now))
    };
    for name in ["world.edit", "world.delete", "item.give"] {
        println!("     {name}: {:?}", check(&p, name, 0)?);
    }
    ensure(
        check(&p, "world.edit", 99)?.allowed() && !check(&p, "world.edit", 100)?.allowed(),
        "a temporary role ends on time",
    )?;
    ensure(
        !check(&p, "world.delete", 0)?.allowed(),
        "deny wins over a wildcard",
    )?;
    ensure(
        p.grant(Some(who), who, Grant::allow("*")?, 0).is_err(),
        "a player cannot promote themselves",
    )
}

pub(super) fn simulate(args: &Args) -> ComfortResult<()> {
    let (players, ticks, seed) = (
        args.number("players", 20)?,
        args.number("ticks", 1200)?,
        args.number("seed", 1)?,
    );
    if !(1..=500).contains(&players) || !(1..=100_000).contains(&ticks) {
        return Err(ComfortError::validation(
            "use 1 to 500 players and up to 100000 ticks",
        ));
    }
    let run = simulation::simulate(players, ticks, seed)?;
    let mut again = simulation::simulate(players, ticks, seed)?;
    again.tick_micros.clone_from(&run.tick_micros);
    println!(
        "{players} players, {ticks} ticks: {} blocks, {} quests, {} crafts, {} payments, {} dialogs, {} messages, {} rejected actions",
        run.blocks_broken, run.quests_completed, run.crafted, run.commands, run.dialogs, run.messages, run.rejected
    );
    ensure(
        run == again,
        &format!("a second run is identical ({:016x})", run.fingerprint),
    )
}
pub(super) fn events(_: &Args) -> ComfortResult<()> {
    let run = simulation::simulate(4, 400, 1)?;
    run.events
        .iter()
        .rev()
        .take(25)
        .rev()
        .for_each(|e| println!("{e}"));
    Ok(())
}

/// Runs a future to completion. The binary already runs inside a runtime, which
/// allows neither blocking on nor dropping another one, so this one lives
/// entirely on its own thread.
fn block_on<T: Send>(
    future: impl std::future::Future<Output = ComfortResult<T>> + Send,
) -> ComfortResult<T> {
    #[cfg(unix)]
    crate::listener::know_items()?;
    let work = || {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .map_err(|e| ComfortError::internal(e.to_string()))?
            .block_on(future)
    };
    std::thread::scope(|s| s.spawn(work).join())
        .map_err(|_| ComfortError::internal("tool panicked"))?
}

#[cfg(unix)]
pub(super) fn ledger(args: &Args) -> ComfortResult<()> {
    let path = std::path::PathBuf::from(args.required("in")?);
    print!("{}", block_on(crate::listener::ledger::inspect(&path))?);
    Ok(())
}
/// Copies a world out of a stopped server's database or a backup of it.
#[cfg(unix)]
pub(super) fn export(args: &Args) -> ComfortResult<()> {
    let id = crate::base::WorldId::parse(args.required("world")?)?;
    let from = std::path::PathBuf::from(args.required("in")?);
    let to = std::path::PathBuf::from(args.required("out")?);
    let world = block_on(crate::listener::ledger::export(&from, &id))?;
    // Checks the finished file, and never replaces one that is there.
    crate::formats::registry()?.export(&to, &world, crate::formats::LIMITS)?;
    println!(
        "{id}, revision {}, is in {}",
        world.revision(),
        to.display()
    );
    Ok(())
}
/// Adds a world to a stopped server. Files can be copied, so nothing of value comes along.
#[cfg(unix)]
pub(super) fn import(args: &Args) -> ComfortResult<()> {
    let root = std::path::PathBuf::from(args.required("root")?);
    let id = crate::base::WorldId::parse(args.required("as")?)?;
    let from = std::path::PathBuf::from(args.required("in")?);
    crate::accounts::validate(&root)?;
    let limits = crate::formats::LIMITS;
    let world: crate::worlds::World = crate::formats::registry()?.import(&from, limits)?;
    let added = block_on(async {
        let result = crate::listener::ledger::import(&root, &world, &id).await;
        result.map_err(|e| ComfortError::storage(e.to_string()))
    });
    added?;
    println!("{id} was added");
    Ok(())
}
#[cfg(not(unix))]
pub(super) fn export(args: &Args) -> ComfortResult<()> {
    ledger(args)
}
#[cfg(not(unix))]
pub(super) fn import(args: &Args) -> ComfortResult<()> {
    ledger(args)
}

/// Moves ledger and accounts of an earlier build into the database.
#[cfg(unix)]
pub(super) fn migrate(args: &Args) -> ComfortResult<()> {
    let root = std::path::PathBuf::from(args.required("root")?);
    let apply = args.switch("apply");
    crate::accounts::place(&root)?;
    let report = block_on(async {
        let moved = crate::listener::ledger::migrate(&root, apply).await;
        moved.map_err(|e| ComfortError::storage(e.to_string()))
    })?;
    print!("{report}");
    println!(
        "{}",
        match apply {
            true => "Moved. The old files are unchanged and no longer used.",
            false => "This is what would be moved. Nothing was changed, repeat with --apply.",
        }
    );
    Ok(())
}
#[cfg(unix)]
pub(super) fn backup(args: &Args) -> ComfortResult<()> {
    let root = std::path::PathBuf::from(args.required("root")?);
    let to = std::path::PathBuf::from(args.required("to")?);
    let made = block_on(async {
        let made = crate::listener::ledger::backup(&root, &to).await;
        made.map_err(|e| ComfortError::storage(e.to_string()))
    })?;
    println!("{}", made.display());
    Ok(())
}
/// Never changes the backup, and never writes over a directory that exists.
#[cfg(unix)]
pub(super) fn restore(args: &Args) -> ComfortResult<()> {
    let from = std::path::PathBuf::from(args.required("from")?);
    let root = args.text("root")?.map(std::path::PathBuf::from);
    let report = block_on(async {
        let done = crate::listener::ledger::restore(&from, root.as_deref()).await;
        done.map_err(|e| ComfortError::storage(e.to_string()))
    })?;
    print!("{report}");
    println!(
        "{}",
        match root {
            Some(root) => format!(
                "Restored to {}. Everyone has to log in again.",
                root.display()
            ),
            None => "The backup is good. Nothing was changed, repeat with --root DIR.".into(),
        }
    );
    Ok(())
}
#[cfg(not(unix))]
pub(super) fn backup(args: &Args) -> ComfortResult<()> {
    ledger(args)
}
#[cfg(not(unix))]
pub(super) fn restore(args: &Args) -> ComfortResult<()> {
    ledger(args)
}
#[cfg(not(unix))]
pub(super) fn migrate(_: &Args) -> ComfortResult<()> {
    Err(ComfortError::validation("the live ledger needs Unix"))
}
#[cfg(not(unix))]
pub(super) fn ledger(_: &Args) -> ComfortResult<()> {
    Err(ComfortError::validation("the live ledger needs Unix"))
}

pub(super) fn recovery(_: &Args) -> ComfortResult<()> {
    block_on(recover())
}
async fn recover() -> ComfortResult<()> {
    let dir = std::env::temp_dir().join(format!("kelp-recovery-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| ComfortError::storage(e.to_string()))?;
    let result = recover_in(&dir.join("state.wal")).await;
    // Only this process created the directory.
    let _ = std::fs::remove_dir_all(&dir);
    result
}
async fn recover_in(file: &std::path::Path) -> ComfortResult<()> {
    let catalog = testing::items();
    let expected = {
        let store = WalStorage::open_wal(file)?;
        let repo = Repository::new(&store);
        let mut e = repo.load_economy(testing::currencies(), &catalog).await?;
        for n in 0..200u64 {
            let tx = TransactionBuilder::new(&format!("t{n}"), "test")?.deposit(
                testing::account(1 + n % 3),
                &testing::pearl(),
                n + 1,
            );
            let prepared = e.prepare(&catalog, tx, n)?;
            repo.commit(&mut e, prepared).await?;
            if n == 120 {
                repo.checkpoint(&e).await?;
            }
        }
        e
    };
    // Simulate a write that was torn by a crash.
    use std::io::Write;
    let mut log = std::fs::OpenOptions::new()
        .append(true)
        .open(file)
        .map_err(|e| ComfortError::storage(e.to_string()))?;
    log.write_all(b"{\"torn\":")
        .map_err(|e| ComfortError::storage(e.to_string()))?;
    drop(log);
    let store = WalStorage::open_wal(file)?;
    let recovered = Repository::new(&store)
        .load_economy(testing::currencies(), &catalog)
        .await?;
    ensure(
        recovered == expected,
        "200 commits, a checkpoint and a torn record recover exactly",
    )
}
