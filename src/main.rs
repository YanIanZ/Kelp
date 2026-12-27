#![forbid(unsafe_code)]
use comfort::prelude::*;
use std::io::{self, Read};

fn config(version: &str) -> ComfortResult<ComfortConfig> {
    if version != "1" {
        return Err(ComfortError::validation("unsupported KELP_CONFIG_VERSION"));
    }
    Ok(ComfortConfig {
        server_name: "Kelp Server".into(),
        ..Default::default()
    })
}

// One captured ENet payload, after decompression. No authority from wire net_id.
fn coordinates(packet: &[u8]) -> ComfortResult<(f32, f32)> {
    let bad = || ComfortError::validation("expected a plain movement frame");
    if !(packet.len() == 60 || (packet.len() == 61 && packet[60] == 0))
        || packet[..4] != 4u32.to_le_bytes()
        || packet[4] != 0
        || packet[16] & 8 != 0
    {
        return Err(bad());
    }
    let field = |i: usize| f32::from_le_bytes(packet[i..i + 4].try_into().expect("checked header"));
    let (x, y) = (field(28), field(32));
    if ![x, y, field(36), field(40)].iter().all(|f| f.is_finite()) {
        return Err(bad());
    }
    Ok((x / 32., y / 32.))
}

fn apply(state: &mut EngineState, id: PlayerId, packet: &[u8]) -> ComfortResult<()> {
    kelp_server::protocol::decode(0, packet)?;
    let (x, y) = coordinates(packet)?;
    let p = state
        .players
        .get(&id)
        .ok_or_else(|| ComfortError::not_found("unknown player"))?;
    let (dx, dy) = (x - p.body.x, y - p.body.y);
    if dx * dx + dy * dy > 1. {
        return Err(ComfortError::validation("replay step exceeds one tile"));
    }
    state.move_player(id, dx, dy)?;
    Ok(())
}

fn replay(engine: &mut ComfortEngine, packet: &[u8]) -> ComfortResult<()> {
    let id = engine.state_mut().spawn_player(
        SessionId::new(1).expect("nonzero"),
        WorldId::parse("REPLAY")?,
        4.,
        5.,
    )?;
    apply(engine.state_mut(), id, packet)?;
    let report = engine.step_tick(0)?;
    let p = &engine.state().players[&id];
    println!(
        r#"{{"event":"replay","x":{},"y":{},"tick_us":{}}}"#,
        p.body.x, p.body.y, report.duration_us
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let version = match std::env::var("KELP_CONFIG_VERSION") {
        Err(std::env::VarError::NotPresent) => "1".into(),
        v => v?,
    };
    let mut engine = ComfortEngine::new(config(&version)?)?;
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd] if cmd == "replay" => {
            let mut packet = Vec::new();
            io::stdin().take(62).read_to_end(&mut packet)?;
            engine.start()?;
            let result = replay(&mut engine, &packet);
            engine.shutdown()?;
            result?;
        }
        [] => {
            let shutdown = engine.shutdown_controller();
            let signal = tokio::spawn(async move {
                let result = tokio::signal::ctrl_c().await;
                shutdown.trigger();
                result
            });
            eprintln!(r#"{{"event":"starting","server":"Kelp Server","network":false}}"#);
            engine.run_until_shutdown().await?;
            signal.await??;
        }
        _ => return Err("usage: kelp-server [replay]".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame() -> [u8; 60] {
        let mut b = [0; 60];
        b[0] = 4;
        b[28..32].copy_from_slice(&144f32.to_le_bytes());
        b[32..36].copy_from_slice(&160f32.to_le_bytes());
        b
    }
    #[test]
    fn validate() {
        assert!(config("2").is_err());
        let mut b = frame();
        for n in 0..60 {
            assert!(coordinates(&b[..n]).is_err())
        }
        assert_eq!(coordinates(&b).unwrap(), (4.5, 5.));
        b[16] = 8;
        assert!(coordinates(&b).is_err());
        b[16] = 0;
        b[36..40].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(coordinates(&b).is_err());
    }
    #[tokio::test]
    async fn isolated_motion() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(config("1")?)?;
        engine.start()?;
        let state = engine.state_mut();
        let world = WorldId::parse("TEST")?;
        let a = state.spawn_player(SessionId::new(1).unwrap(), world.clone(), 4., 5.)?;
        let b = state.spawn_player(SessionId::new(2).unwrap(), world, 8., 5.)?;
        let mut bytes = frame();
        bytes[8] = 2;
        apply(state, a, &bytes)?;
        assert_eq!(state.players[&a].body.x, 4.5);
        assert_eq!(state.players[&b].body.x, 8.);
        assert!(apply(state, b, &bytes).is_err());
        assert_eq!(state.players[&b].body.x, 8.);
        engine.step_tick(0)?;
        engine.shutdown()
    }
}
