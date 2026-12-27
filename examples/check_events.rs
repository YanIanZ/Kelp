//! Read length-delimited events from tools/check_events.py. No packet logging.
use kelp_server::protocol::*;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};
fn main() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut frame = Vec::new();
    let mut counts = BTreeMap::new();
    let mut failed = false;
    let mut total = 0;
    loop {
        let mut meta = [0; 6];
        if input.read(&mut meta[..1])? == 0 {
            break;
        }
        input.read_exact(&mut meta[1..])?;
        let dir = match meta[0] {
            0 => Direction::Client,
            1 => Direction::Server,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        let n = u32::from_le_bytes(meta[2..].try_into().unwrap()) as usize;
        if !(4..=MAX_PACKET).contains(&n) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        frame.resize(n, 0);
        input.read_exact(&mut frame)?;
        let kind = u32::from_le_bytes(frame[..4].try_into().unwrap());
        let ok = decode_from(dir, meta[1], &frame).is_ok();
        *counts.entry((meta[0], kind, ok)).or_insert(0usize) += 1;
        failed |= !ok;
        total += 1;
    }
    for ((dir, kind, ok), count) in counts {
        println!("direction={dir} kind={kind} accepted={ok} count={count}")
    }
    println!("checked={total}");
    if failed || total == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}
