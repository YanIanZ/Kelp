//! Measures what durable commits cost the simulation. Not part of the normal run:
//! `cargo test --release --lib storage_load -- --ignored --nocapture`
//! `KELP_LOAD_DIR` selects the disk. `tools/postgres_load.sh` measures PostgreSQL.
use super::tests::{order, who};
use super::*;
use comfort::prelude::{ComfortConfig, ComfortEngine};
use std::time::{Duration, Instant};

const STEP: Duration = Duration::from_millis(50);

fn row(name: &str, mut samples: Vec<Duration>) {
    samples.sort_unstable();
    let at = |p: usize| samples[(samples.len() * p).div_ceil(100).max(1) - 1].as_micros();
    println!(
        "{name:<34} n={:<5} p50={:>7} p95={:>7} p99={:>7} max={:>7} us",
        samples.len(),
        at(50),
        at(95),
        at(99),
        at(100)
    );
}

/// Places and digs one block per call, always a valid change.
struct Digger {
    id: WorldId,
    account: AccountId,
    column: u32,
    placed: bool,
}
impl Digger {
    async fn step(&mut self, ledger: &Ledger) -> ComfortResult<()> {
        let tools = [(18, 1), (32, 1)];
        let (cell, dirt) = match self.placed {
            false => (TileCell::solid(item(2)), 9),
            true => (TileCell::AIR, 10),
        };
        let bag = [vec![(2, dirt)], tools.to_vec()].concat();
        let place = (self.column, 0);
        ledger
            .edit_later(self.account, &self.id, place, cell, &bag)
            .await?;
        self.placed = !self.placed;
        Ok(())
    }
}

fn wal(store: WalStorage) -> Backend {
    Backend::Wal(Box::new(store))
}

/// An empty durable store. With `KELP_LOAD_PG`, the socket directory of a disposable
/// cluster, it is the database `load_<run>`, which the script has created.
async fn durable(dir: &Path, run: u32) -> ComfortResult<Backend> {
    #[cfg(feature = "postgres")]
    if let Ok(socket) = std::env::var("KELP_LOAD_PG") {
        use comfort::adapters::postgres::{PostgresConfig, PostgresStorage};
        let user = std::env::var("PGUSER").expect("PGUSER");
        // Limits as in `Ledger::connect`.
        let store = PostgresStorage::connect_and_migrate(PostgresConfig {
            connection_url: format!("host={socket} user={user} dbname=load_{run} sslmode=disable"),
            max_concurrency: 4,
            query_timeout_ms: 2_000,
        })
        .await?;
        return Ok(Backend::Postgres(store));
    }
    Ok(wal(WalStorage::open_wal(dir.join(format!("{run}.wal")))?))
}

async fn prepare(backend: Backend, players: u64) -> ComfortResult<(Ledger, Vec<Digger>)> {
    let ledger = Ledger::start(backend, Options::default()).await?;
    let mut engine = ComfortEngine::new(ComfortConfig::default())?;
    let id = WorldId::parse("LOAD")?;
    ledger.enter(engine.state_mut(), &id, None).await?;
    let mut all = Vec::new();
    for n in 1..=players {
        ledger.purchase(who(n), order(n, 10, 0, 1)).await?;
        all.push(Digger {
            id: id.clone(),
            account: who(n),
            column: n as u32,
            placed: false,
        });
    }
    Ok((ledger, all))
}

#[tokio::test]
#[ignore = "measurement"]
async fn storage_load() -> ComfortResult<()> {
    let root = std::env::var_os("KELP_LOAD_DIR").map_or_else(std::env::temp_dir, Into::into);
    let dir = root.join(format!("kelp-load-{}", crate::accounts::random_id()?.get()));
    std::fs::create_dir(&dir).unwrap();
    for (name, synced) in [("commit, memory only", false), ("commit, synced", true)] {
        let backend = match synced {
            true => durable(&dir, 0).await?,
            false => wal(WalStorage::in_memory()),
        };
        let (ledger, mut players) = prepare(backend, 1).await?;
        let begin = Instant::now();
        let mut times = Vec::new();
        while times.len() < 1000 && begin.elapsed() < Duration::from_secs(8) {
            let t = Instant::now();
            players[0].step(&ledger).await?;
            assert!(ledger.store_edits().await.is_empty());
            times.push(t.elapsed());
        }
        let rate = times.len() as f64 / begin.elapsed().as_secs_f64();
        row(name, times);
        println!("{:<34} {rate:.0} commits/s", "");
    }
    // Every player edits as fast as the listener allows, about six times a second.
    // Both ways alternate, because the speed of a disk changes over time.
    for (run, (count, waiting)) in (1..).zip([
        (32u64, true),
        (32, false),
        (64, true),
        (64, false),
        (64, true),
        (64, false),
    ]) {
        let (ledger, mut players) = prepare(durable(&dir, run).await?, count).await?;
        let (mut steps, mut shown) = (Vec::new(), Vec::new());
        let mut made: Vec<(u64, Instant)> = Vec::new();
        let (mut due, mut next) = (0f64, 0usize);
        for tick in 0..120u64 {
            let t = Instant::now();
            due += count as f64 * 6.0 / 20.0;
            while due >= 1.0 {
                let n = next % players.len();
                players[n].step(&ledger).await?;
                // The number of the batch that is still open.
                made.push((ledger.state.lock().await.ticket, Instant::now()));
                next += 1;
                due -= 1.0;
            }
            match waiting {
                true => ledger.maintain(tick * 50).await?,
                false => ledger.work(tick * 50).await?,
            }
            steps.push(t.elapsed());
            // The listener looks at least every 10 ms.
            loop {
                let (decided, lost) = ledger.progress().await;
                assert!(lost.is_empty());
                made.retain(|(ticket, at)| {
                    let stored = *ticket < decided;
                    shown.extend(stored.then(|| at.elapsed()));
                    !stored
                });
                let Some(left) = STEP.checked_sub(t.elapsed()) else {
                    break;
                };
                tokio::time::sleep(left.min(Duration::from_millis(10))).await;
            }
        }
        let late = steps.iter().filter(|t| **t > STEP).count();
        let how = if waiting { "waits" } else { "goes on" };
        row(&format!("{count} building, step {how}"), steps);
        row("  until an edit is stored", shown);
        println!("  {late}/120 steps over 50 ms");
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

/// What a purchase, a change of rights and entering a stored world cost the step they
/// happen in, while others build.
#[tokio::test]
#[ignore = "measurement"]
async fn storage_requests() -> ComfortResult<()> {
    use crate::permissions::{Access, AccessChange};
    use crate::worlds::Policy;
    let dir = super::tests::Dir::new();
    for (run, waiting) in [true, false, true, false].into_iter().enumerate() {
        let file = dir.0.join(format!("{run}.wal"));
        let options = Options {
            enforce: true,
            ..Options::default()
        };
        let ledger = Ledger::start(wal(WalStorage::open_wal(file)?), options).await?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse("MINE")?;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        let mut builder = Digger {
            id: id.clone(),
            account: who(1),
            column: 1,
            placed: false,
        };
        ledger.purchase(who(1), order(1, 10, 0, 1)).await?;
        let mut times = [Vec::new(), Vec::new(), Vec::new()];
        for tick in 0..90u64 {
            let begin = Instant::now();
            builder.step(&ledger).await?;
            let t = Instant::now();
            match tick % 3 {
                0 => drop(ledger.purchase_later(who(2), order(tick, 1, 0, 1)).await?),
                1 => {
                    let level = [Access::Build, Access::Visit][tick as usize % 2];
                    let change = AccessChange::SetLevel {
                        target: who(2),
                        level,
                    };
                    let change = Policy::Access(change);
                    drop(ledger.manage_later(who(1), &id, change).await?);
                }
                _ => {
                    let mut engine = ComfortEngine::new(ComfortConfig::default())?;
                    let t = Instant::now();
                    ledger.enter(engine.state_mut(), &id, None).await?;
                    ledger.bag(who(2)).await?;
                    if waiting {
                        assert!(ledger.store_edits().await.is_empty());
                    }
                    times[2].push(t.elapsed());
                }
            }
            if tick % 3 < 2 {
                if waiting {
                    assert!(ledger.store_edits().await.is_empty());
                }
                times[tick as usize % 3].push(t.elapsed());
            }
            ledger.work(tick * 50).await?;
            tokio::time::sleep(STEP.saturating_sub(begin.elapsed())).await;
        }
        assert!(ledger.store_edits().await.is_empty());
        println!("{}", if waiting { "waits" } else { "goes on" });
        for (name, samples) in ["  purchase", "  rights", "  enter"].iter().zip(times) {
            row(name, samples);
        }
    }
    Ok(())
}

/// A long building session must not leave a journal that a restart refuses.
#[tokio::test]
async fn a_long_session_can_be_recovered_after_a_crash() -> ComfortResult<()> {
    let (ledger, mut players) = prepare(wal(WalStorage::in_memory()), 4).await?;
    // Building without a break for ten minutes, saved on schedule, then a crash.
    let mut longest = 0;
    for tick in 0..12_000u64 {
        ledger.maintain(tick * 50).await?;
        for p in &mut players {
            p.step(&ledger).await?;
        }
        assert!(ledger.store_edits().await.is_empty());
        if tick % 100 == 0 {
            let left = ledger.kv().list_keys("journal", "", 10_000).await?;
            longest = longest.max(left.len());
        }
    }
    assert!(longest < 500, "{longest} journal entries");
    let r = ledger.recover().await?;
    assert_eq!(r.economy, ledger.state.lock().await.economy);
    Ok(())
}

#[tokio::test]
#[ignore = "measurement"]
async fn storage_log() -> ComfortResult<()> {
    let dir = super::tests::Dir::new();
    // Growth of the log, and the pause for compacting it at the usual size.
    let (ledger, mut players) =
        prepare(wal(WalStorage::open_wal(dir.0.join("log.wal"))?), 64).await?;
    let Backend::Wal(log) = &*ledger.backend else {
        unreachable!()
    };
    let start = log.wal_bytes();
    for _ in 0..100 {
        for p in &mut players {
            p.step(&ledger).await?;
        }
        assert!(ledger.store_edits().await.is_empty());
    }
    println!("log: {} bytes per edit", (log.wal_bytes() - start) / 6400);
    let filler = bytes::Bytes::from(vec![7; 1024 * 1024]);
    while log.wal_bytes() <= LOG_BYTES {
        log.put_cas(
            comfort::prelude::StorageActor::System,
            "filler",
            "x",
            filler.clone(),
            None,
        )
        .await?;
    }
    let (t, before) = (Instant::now(), log.wal_bytes());
    shrink(&ledger.backend, 0, LOG_BYTES)?;
    println!(
        "compacting {before} to {} bytes took {:?}",
        log.wal_bytes(),
        t.elapsed()
    );
    Ok(())
}
