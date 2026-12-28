use comfort::prelude::*;
use kelp_server::{
    admission::Admission,
    building::{self, Edit},
};

#[tokio::test]
async fn conserve_bricks_and_reject_duplicate_edits() -> ComfortResult<()> {
    let mut engine = ComfortEngine::new(ComfortConfig::default())?;
    engine.start()?;
    let state = engine.state_mut();
    building::register(state)?;
    let mut gate = Admission::new(64, 228)?;
    let password = SecretValue::new(b"only for this workshop test".to_vec());
    let phc = PasswordVault::default().hash_password(&password)?;
    let ticket = gate.issue(AccountId::new(1).unwrap(), &phc, &password)?;
    let mut login = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
    login.extend(ticket.expose_bytes());
    let peer = gate.connect(0)?;
    gate.login(peer, 0, &login)?;
    let world = WorldId::parse("REEF")?;
    let player = gate.spawn(state, peer, world.clone(), 4., 5.)?;
    let brick = ItemId::new(30001).unwrap();
    state
        .players
        .get_mut(&player)
        .unwrap()
        .inventory
        .try_add(&state.items, brick, 1)?;
    gate.edit_tile(state, peer, 6, 5, Edit::Place)?;
    assert!(gate.edit_tile(state, peer, 6, 5, Edit::Harvest).is_err());
    assert_eq!(state.players[&player].inventory.count_of(brick), 0);
    assert_eq!(
        state.worlds[&world].get_tile(6, 5),
        Some(TileCell::solid(brick))
    );
    engine.step_tick(50)?;
    gate.edit_tile(engine.state_mut(), peer, 6, 5, Edit::Harvest)?;
    for (i, (x, y)) in [(4, 5), (30, 5), (u32::MAX, 5)].into_iter().enumerate() {
        engine.step_tick(100 + i as u64 * 50)?;
        assert!(gate
            .edit_tile(engine.state_mut(), peer, x, y, Edit::Place)
            .is_err());
    }
    assert_eq!(engine.state().players[&player].inventory.count_of(brick), 1);
    assert_eq!(
        engine.state().worlds[&world].get_tile(6, 5),
        Some(TileCell::AIR)
    );
    gate.disconnect(engine.state_mut(), peer)?;
    assert!(gate
        .edit_tile(engine.state_mut(), peer, 6, 5, Edit::Place)
        .is_err());
    engine.shutdown()
}
