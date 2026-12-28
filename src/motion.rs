use comfort::prelude::*;
// One captured ENet payload, after decompression. No authority from wire net_id.
pub fn coordinates(packet: &[u8]) -> ComfortResult<(f32, f32)> {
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

pub fn apply(state: &mut EngineState, id: PlayerId, packet: &[u8]) -> ComfortResult<()> {
    crate::protocol::decode(0, packet)?;
    let (x, y) = coordinates(packet)?;
    let p = state
        .players
        .get(&id)
        .ok_or_else(|| ComfortError::not_found("unknown player"))?;
    let (dx, dy) = (x - p.body.x, y - p.body.y);
    if dx * dx + dy * dy > 1. {
        return Err(ComfortError::validation("replay step exceeds one tile"));
    }
    // Admission checks the transport owner. This wire format has no trusted
    // sequence, so permit only one move per authoritative simulation tick.
    let sequence = state
        .current_tick
        .0
        .checked_add(1)
        .ok_or_else(|| ComfortError::limit_exceeded("movement sequence"))?;
    state.move_intent(p.session_id, id, sequence, dx, dy)?;
    Ok(())
}
