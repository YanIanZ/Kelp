//! In-process admission and Comfort tick benchmark. No network or storage traffic.
//!
//! `session_load TIER [SECONDS]`: the tier is the number of sessions, and the run
//! keeps all of them moving for that many seconds (60 by default).
use comfort::prelude::*;
use kelp_server::admission::Admission;
use std::time::Instant;

/// One sample per simulation step, so a run of `seconds` at the tick rate fits.
fn steps_for(seconds: u64, tick_rate: u64) -> usize {
    usize::try_from(seconds.saturating_mul(tick_rate.max(1)).max(2)).unwrap_or(2)
}

/// The value at `percent` of sorted samples, nearest rank.
fn at(samples: &[u128], percent: usize) -> u128 {
    let rank = (samples.len() * percent).div_ceil(100).max(1);
    samples[(rank - 1).min(samples.len() - 1)]
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ComfortResult<()> {
    let n = match std::env::args().nth(1).as_deref() {
        Some("10") => 10,
        Some("25") => 25,
        Some("50") => 50,
        Some("100") | None => 100,
        Some("500") => 500,
        Some("1000") => 1000,
        Some("5000") => 5000,
        _ => return Err(ComfortError::config("unsupported tier")),
    };
    let seconds = std::env::args()
        .nth(2)
        .map(|arg| arg.parse::<u64>())
        .transpose()
        .map_err(|_| ComfortError::config("unsupported duration"))?
        .unwrap_or(60);
    let mut engine = ComfortEngine::new(ComfortConfig::default())?;
    engine.start()?;
    let mut gate = Admission::new((n * 2).max(64), 228)?;
    let mut peers = Vec::with_capacity(n);
    let password = SecretValue::new(b"disposable synthetic benchmark".to_vec());
    let hash = PasswordVault::default().hash_password(&password)?;
    let start = Instant::now();
    for i in 0..n {
        let account = AccountId::new(i as u64 + 1).unwrap();
        let ticket = gate.issue(account, &hash, &password)?;
        let peer = gate.connect(i as u32)?;
        let mut login = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
        login.extend(ticket.expose_bytes());
        assert_eq!(gate.login(peer, 0, &login)?, account);
        let world = WorldId::parse(format!("QA{}", i / 50))?;
        gate.spawn(engine.state_mut(), peer, world, 4., 5.)?;
        peers.push(peer);
    }
    let login_ms = start.elapsed().as_millis();
    let tick_rate = u64::from(engine.state().config.engine.tick_rate_hz.max(1));
    let steps = steps_for(seconds, tick_rate);
    let mut samples = Vec::with_capacity(steps);
    let mut packet = [0; 61];
    packet[0] = 4;
    packet[32..36].copy_from_slice(&160f32.to_le_bytes());
    let period = 1000 / tick_rate;
    let begun = Instant::now();
    // Paced to the tick rate, so that a tier of `seconds` lasts that long in real time
    // and every step carries the moves of all players at once.
    let mut slept = 0u128;
    for tick in 1..=steps as u64 {
        let begin = Instant::now();
        let x = if tick % 2 == 0 { 128f32 } else { 136f32 };
        packet[28..32].copy_from_slice(&x.to_le_bytes());
        for peer in &peers {
            gate.movement(engine.state_mut(), *peer, 0, &packet)?;
        }
        engine.step_tick(tick * period)?;
        engine.state_mut().events.clear();
        assert_eq!(engine.state().players.len(), n);
        samples.push(begin.elapsed().as_micros());
        let due = begun + std::time::Duration::from_millis(tick * period);
        if let Some(left) = due.checked_duration_since(Instant::now()) {
            slept += left.as_micros();
            std::thread::sleep(left);
        }
    }
    let wall = begun.elapsed().as_secs_f64();
    let moves_per_s = (steps * n) as f64 / wall.max(f64::MIN_POSITIVE);
    samples.sort_unstable();
    for peer in peers {
        gate.disconnect(engine.state_mut(), peer)?;
    }
    assert!(engine.state().players.is_empty());
    engine.shutdown()?;
    let [p50, p95, p99] = [50, 95, 99].map(|p| at(&samples, p));
    println!(
        "sessions={n} seconds={seconds} steps={steps} login_ms={login_ms} \
         tick_p50_us={p50} tick_p95_us={p95} tick_p99_us={p99} tick_max_us={} \
         moves_per_s={moves_per_s:.0} slept_ms={}",
        samples[samples.len() - 1],
        slept / 1000
    );
    Ok(())
}
