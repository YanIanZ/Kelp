//! In-process admission and Comfort tick benchmark. No network or storage traffic.
use comfort::prelude::*;
use kelp_server::admission::Admission;
use std::time::Instant;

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
    let mut samples = Vec::with_capacity(200);
    let mut packet = [0; 61];
    packet[0] = 4;
    packet[32..36].copy_from_slice(&160f32.to_le_bytes());
    let period = 1000 / u64::from(engine.state().config.engine.tick_rate_hz.max(1));
    let start = Instant::now();
    for tick in 1..=200 {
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
    }
    let throughput = (200 * n) as f64 / start.elapsed().as_secs_f64();
    samples.sort_unstable();
    for peer in peers {
        gate.disconnect(engine.state_mut(), peer)?;
    }
    assert!(engine.state().players.is_empty());
    engine.shutdown()?;
    println!("sessions={n} login_ms={login_ms} tick_p50_us={} tick_p95_us={} tick_p99_us={} moves_per_s={throughput:.0}", samples[99], samples[189], samples[197]);
    Ok(())
}
