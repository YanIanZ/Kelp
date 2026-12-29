use comfort::prelude::*;
use kelp_server::admission::Admission;

#[tokio::test]
async fn bind_rotate_and_reject_stale_handles() -> ComfortResult<()> {
    let mut gate = Admission::new(64, 228)?;
    let id = AccountId::new(8).unwrap();
    let password = SecretValue::new(b"test-only passphrase".to_vec());
    let phc = PasswordVault::default().hash_password(&password)?;
    let issue = |gate: &mut Admission| -> ComfortResult<Vec<u8>> {
        let ticket = gate.issue(id, &phc, &password)?;
        let mut frame = b"\x01\0\0\0protocol|228\nltoken|".to_vec();
        frame.extend_from_slice(ticket.expose_bytes());
        frame.push(0);
        Ok(frame)
    };
    let mut engine = ComfortEngine::new(ComfortConfig::default())?;
    let state = engine.state_mut();
    let mut login = issue(&mut gate)?;
    let a = gate.connect(1)?;
    let replay = gate.connect(2)?;
    let packet = b"\x02\0\0\0action|enter_game\0";
    assert!(gate.receive(a, 0, packet).is_err());
    assert!(gate.login(a, 1, &login).is_err());
    login[13] = b'3';
    assert!(gate.login(a, 0, &login).is_err());
    login[13] = b'2';
    assert_eq!(gate.login(a, 0, &login)?, id);
    assert!(gate.login(replay, 0, &login).is_err());
    assert!(gate.receive(a, 0, &login).is_err());
    assert!(gate.authorize(a, Permission::AdminMetricsRead).is_err());
    assert_eq!(gate.receive(a, 0, packet)?.0, id);
    let world = WorldId::parse("TEST")?;
    let player = gate.spawn(state, a, world.clone(), 4., 5.)?;
    assert!(gate.spawn(state, a, world.clone(), 4., 5.).is_err());
    assert!(state.players.contains_key(&player));
    assert_eq!(
        state.worlds[&world].interest().query_observers(4., 5.),
        vec![player]
    );
    let mut motion = [0u8; 60];
    motion[0] = 4;
    motion[28..32].copy_from_slice(&144f32.to_le_bytes());
    motion[32..36].copy_from_slice(&160f32.to_le_bytes());
    assert!(gate.movement(state, replay, 0, &motion).is_err());
    assert!(gate.movement(state, a, 1, &motion).is_err());
    assert_eq!(state.players[&player].body.x, 4.);
    gate.disconnect(state, replay)?;
    let next = issue(&mut gate)?;
    let b = gate.connect(2)?;
    assert!(gate.receive(a, 0, packet).is_err());
    assert_eq!(gate.login(b, 0, &next)?, id);
    assert!(gate.expire(state) == vec![a]);
    assert!(!state.players.contains_key(&player));
    assert!(state.worlds[&world]
        .interest()
        .query_observers(4., 5.)
        .is_empty());
    assert!(gate.movement(state, a, 0, &motion).is_err());
    let c = gate.connect(1)?;
    assert!(gate.disconnect(state, a).is_err());
    gate.disconnect(state, b)?;
    assert!(gate.login(c, 0, &next).is_err());
    Ok(())
}
