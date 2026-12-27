//! One borrowed, reassembled ENet event. Never interpret a UDP datagram here.
use comfort::prelude::*;

pub const MAX_PACKET: usize = 8 * 1024 * 1024;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Client,
    Server,
}

pub enum Payload<'a> {
    // Complete binary body, including the original trailer.
    Binary(u32, &'a [u8]),
    Text(u32, &'a str),
    Update { header: &'a [u8], extra: &'a [u8] },
}
fn bad() -> ComfortError {
    ComfortError::validation("invalid legacy event")
}
fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().expect("validated header"))
}

pub fn decode(channel: u8, b: &[u8]) -> ComfortResult<Payload<'_>> {
    decode_from(Direction::Client, channel, b)
}

fn sections(mut body: &[u8], widths: &[usize]) -> bool {
    let Some(rest) = body.get(4..) else {
        return false;
    };
    body = rest;
    for &width in widths {
        let Some((&count, rest)) = body.split_first() else {
            return false;
        };
        let Some(next) = rest.get(usize::from(count) * width..) else {
            return false;
        };
        body = next;
    }
    body.len() == 1
}

/// Direction must be assigned by the transport, never inferred from a packet.
pub fn decode_from(direction: Direction, channel: u8, b: &[u8]) -> ComfortResult<Payload<'_>> {
    let server = direction == Direction::Server;
    if channel != 0 || !(4..=MAX_PACKET).contains(&b.len()) {
        return Err(bad());
    }
    let body = &b[4..];
    match word(b) {
        kind @ 1..=3 => {
            let text = body.strip_suffix(&[0]).unwrap_or(body);
            if text.len() > 8192 || text.contains(&0) {
                return Err(bad());
            }
            Ok(Payload::Text(
                kind,
                std::str::from_utf8(text).map_err(|_| bad())?,
            ))
        }
        4 if body.len() >= 56 => {
            let (header, tail) = body.split_at(56);
            let size = if header[12] & 8 != 0 {
                word(&header[52..]) as usize
            } else {
                0
            };
            // Legacy tile_update_frame_for pads the visual to at least 56
            // bytes and leaves data_size at zero. Only the server emits it.
            if server && header[0] == 5 && header[12] & 8 != 0 && size == 0 && tail.len() >= 57 {
                let extra = tail.strip_suffix(&[0]).ok_or_else(bad)?;
                return Ok(Payload::Update { header, extra });
            }
            let suffix = tail.get(size..).ok_or_else(bad)?;
            // A nonzero trailer is common in legacy server output. Preserve it
            // in the original event, never include it in the declared payload.
            if !(matches!(suffix, [] | [0]) || (server && suffix.len() == 1)) {
                return Err(bad());
            }
            Ok(Payload::Update {
                header,
                extra: &tail[..size],
            })
        }
        kind @ (6 | 7) if server && !body.is_empty() => Ok(Payload::Binary(kind, body)),
        9 if server && sections(body, &[8, 24]) => Ok(Payload::Binary(9, body)),
        10 if server && sections(body, &[12, 8, 1, 3, 6, 8]) => Ok(Payload::Binary(10, body)),
        10 if !server && body.len() >= 5 && body[4] <= 16 => {
            let end = 5 + 12 * usize::from(body[4]);
            if !matches!(body.get(end..), Some([] | [0])) {
                return Err(bad());
            }
            Ok(Payload::Binary(10, body))
        }
        11 if !server && (5..=9).contains(&body.len()) => Ok(Payload::Binary(11, body)),
        _ => Err(bad()),
    }
}

// This only extracts the opaque credential. Verification belongs to the issuer.
pub fn login_token(packet: &[u8]) -> ComfortResult<&str> {
    login_fields(packet).map(|(_, token)| token)
}

pub fn login_fields(packet: &[u8]) -> ComfortResult<(u32, &str)> {
    let Payload::Text(_, text) = decode(0, packet)? else {
        return Err(bad());
    };
    let (mut protocol, mut token) = (None, None);
    for line in text.lines() {
        let Some((key, value)) = line.split_once('|') else {
            continue;
        };
        match key {
            "protocol" => {
                if protocol.is_some() {
                    return Err(bad());
                }
                protocol = Some(value.parse::<u32>().map_err(|_| bad())?)
            }
            "ltoken" => {
                if token.is_some() || value.is_empty() || value.chars().any(char::is_control) {
                    return Err(bad());
                }
                token = Some(value)
            }
            _ => {}
        }
    }
    Ok((protocol.ok_or_else(bad)?, token.ok_or_else(bad)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_lengths() {
        let mut p = vec![0; 63];
        p[0] = 4;
        p[16] = 8;
        p[56] = 3;
        for n in 0..63 {
            assert!(decode(0, &p[..n]).is_err())
        }
        assert!(decode(1, &p).is_err());
        assert!(decode(0, &p).is_ok());
        p.push(0);
        assert!(decode(0, &p).is_ok());
        p.push(0);
        assert!(decode(0, &p).is_err());
        p[56..60].fill(255);
        assert!(decode(0, &p).is_err());
        assert!(decode(0, &vec![0; MAX_PACKET + 1]).is_err());
    }
    #[test]
    fn login_boundaries() {
        for s in [
            "protocol|1",
            "ltoken|x",
            "protocol|1\nltoken|a\nltoken|b",
            "protocol|1\nltoken|x\0bad",
            "protocol|x\nltoken|a",
        ] {
            let mut p = 2u32.to_le_bytes().to_vec();
            p.extend(s.as_bytes());
            assert!(login_token(&p).is_err());
        }
        assert_eq!(
            login_token(b"\x02\0\0\0protocol|1\r\nltoken|fixture\0").unwrap(),
            "fixture"
        );
    }
}
