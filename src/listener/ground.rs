//! Items on the ground as clients see them. Clients number objects themselves: each new one
//! gets the next number. So numbers are given out when an object is announced, which is after
//! it was stored, and never when it is dropped.
use super::*;
use crate::base::Vec2;
use crate::entities::{Lying, Seen};
use crate::logon;
use crate::worlds::TILE;
use std::collections::BTreeMap;

pub(super) const FRAME: usize = 60;
/// How far in front of a player things land, in pixels, and how much that varies. From the
/// middle of the entrance they land beside it.
const THROW: (i32, u64) = (24, 8);
const NOTICE_EVERY_MS: u64 = 3_000;

/// What clients in one world have been told.
#[derive(Default)]
struct Shown {
    last: u32,
    objects: BTreeMap<u32, Lying>,
}

pub(super) struct Grounds {
    worlds: BTreeMap<WorldId, Shown>,
    /// Who looks to the left.
    pub left: [bool; LIMIT],
    told: [u64; LIMIT],
}

impl Default for Grounds {
    fn default() -> Self {
        Self {
            worlds: BTreeMap::new(),
            left: [false; LIMIT],
            told: [0; LIMIT],
        }
    }
}

/// The end of a map packet: the last number, then every object.
pub(crate) type Objects = (u32, Vec<(u32, Lying)>);

impl Grounds {
    fn knows(&self, world: &WorldId) -> bool {
        self.worlds.contains_key(world)
    }
    fn begin(&mut self, world: &WorldId, lying: Vec<Lying>) {
        let objects: BTreeMap<_, _> = (1..).zip(lying).collect();
        let last = objects.len() as u32;
        self.worlds.insert(world.clone(), Shown { last, objects });
    }
    fn objects(&self, world: &WorldId) -> Objects {
        self.worlds.get(world).map_or((0, Vec::new()), |s| {
            (s.last, s.objects.iter().map(|(n, l)| (*n, *l)).collect())
        })
    }
    fn find(&self, world: &WorldId, object: u32) -> Option<Lying> {
        self.worlds.get(world)?.objects.get(&object).copied()
    }
    /// Notes a stored change and returns the packet for everyone in the world. `by` is the
    /// player who took or dropped something.
    pub fn announce(&mut self, world: &WorldId, seen: &Seen, by: u32) -> Option<[u8; FRAME]> {
        let shown = self.worlds.get_mut(world)?;
        let known = |pile: u64| {
            let mut all = shown.objects.iter();
            all.find(|(_, l)| l.pile == pile).map(|(n, _)| *n)
        };
        Some(match seen {
            Seen::New(l) => {
                shown.last += 1;
                shown.objects.insert(shown.last, *l);
                object(-1, by as i32, Some(l), l.item.get() as u32)
            }
            Seen::Count(l) => {
                let n = known(l.pile)?;
                shown.objects.insert(n, *l);
                object(-3, n as i32, Some(l), l.item.get() as u32)
            }
            Seen::Gone(pile) => {
                let n = known(*pile)?;
                shown.objects.remove(&n);
                object(by as i32, -1, None, n)
            }
            Seen::Merged(pile) => {
                let n = known(*pile)?;
                shown.objects.remove(&n);
                object(-2, -1, None, n)
            }
        })
    }
    fn may_tell(&mut self, slot: usize, now: u64) -> bool {
        let free = now >= self.told[slot];
        if free {
            self.told[slot] = now + NOTICE_EVERY_MS;
        }
        free
    }
}

/// A packet about one object. The first number says what happens: -1 is a new one, -2 one that
/// vanishes, -3 another amount, and a player takes it.
fn object(what: i32, who: i32, lying: Option<&Lying>, value: u32) -> [u8; FRAME] {
    let mut out = [0u8; FRAME];
    (out[0], out[4]) = (4, 14);
    out[8..12].copy_from_slice(&what.to_le_bytes());
    out[12..16].copy_from_slice(&who.to_le_bytes());
    out[24..28].copy_from_slice(&value.to_le_bytes());
    if let Some(l) = lying {
        for (at, n) in [(20, l.count), (28, l.x), (32, l.y)] {
            out[at..at + 4].copy_from_slice(&(n as f32).to_le_bytes());
        }
    }
    out
}

/// Writes the objects of a map packet.
pub(crate) fn write((last, objects): &Objects, map: &mut Vec<u8>) {
    map.extend((objects.len() as u32).to_le_bytes());
    map.extend(last.to_le_bytes());
    for (n, l) in objects {
        map.extend((l.item.get() as u16).to_le_bytes());
        map.extend((l.x as f32).to_le_bytes());
        map.extend((l.y as f32).to_le_bytes());
        map.extend([l.count.min(255) as u8, 0]);
        map.extend(n.to_le_bytes());
    }
}

impl Connections {
    /// What a player who enters sees on the ground.
    pub(super) async fn objects_in(&mut self, world: &WorldId) -> ComfortResult<Objects> {
        if !self.grounds.knows(world) {
            let lying = self.ledger.lying(world).await?;
            self.grounds.begin(world, lying);
        }
        Ok(self.grounds.objects(world))
    }

    /// Opens the question after a click on "drop" or "trash". None for other packets.
    pub(super) fn asks_to_part(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        text: &str,
    ) -> Option<Arc<[u8]>> {
        let trash = match dialogs::field(text, "action")? {
            "drop" => false,
            "trash" => true,
            _ => return None,
        };
        let raw = dialogs::field(text, "itemID").and_then(|n| n.trim().parse::<u32>().ok());
        let raw = raw.unwrap_or(0);
        let held = self.held(state, slot, raw);
        if held == 0 {
            return Some(Arc::from([]));
        }
        if matches!(raw, 18 | 32) {
            let text = "You'd be sorry if you lost that!";
            return Some(logon::overlay(text).into());
        }
        // What was offered in a trade must not vanish from the bag meanwhile.
        if self.deal_of(account).is_some() {
            let text = "Finish your trade first.";
            return Some(logon::overlay(text).into());
        }
        self.ask_to_part(slot, raw, held, trash);
        Some(Arc::from([]))
    }

    /// Drops or trashes what was entered in the question.
    pub(super) async fn part(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (raw, count): (u32, u32),
        trash: bool,
    ) -> ComfortResult<()> {
        let gone = || ComfortError::not_found("player");
        let (player, world) = self.here(state, slot).ok_or_else(gone)?;
        let name = blocks::name(raw).unwrap_or("item".into());
        let change = if trash {
            let ticket = self.ledger.trash_later(account, (raw, count)).await?;
            (
                ticket,
                tools::Change::Trashed(format!("{count} {name} trashed.")),
            )
        } else {
            let body = state.players.get(&player).ok_or_else(gone)?.body;
            let at = self.landing(slot, (body.x, body.y))?;
            // Something under the door could not be reached or seen.
            let tile = |n: u32| (n + TILE / 4) / TILE;
            let there = state.worlds.get(&world);
            let there = there.and_then(|w| w.get_tile(tile(at.0), tile(at.1)));
            if there.is_some_and(|t| t.fg_raw == terrain::EXIT) {
                return Err(ComfortError::conflict(
                    "You can't drop items on the white door.",
                ));
            }
            let moved = self.ledger.drop_later(account, &world, (raw, count), at);
            let moved = moved.await?;
            let by = player.get() as u32;
            let (seen, text, purse) = (moved.seen, None, None);
            let change = tools::Change::Ground {
                world,
                seen,
                by,
                text,
                purse,
            };
            (moved.ticket, change)
        };
        self.unconfirmed.push(tools::Unconfirmed {
            ticket: change.0,
            account,
            change: change.1,
        });
        self.sync(state, account).await.map(drop)
    }

    /// Where something lands that a player drops, in pixels.
    fn landing(&mut self, slot: usize, (x, y): (f32, f32)) -> ComfortResult<(u32, u32)> {
        let far = THROW.0 + self.farm.below(THROW.1) as i32;
        let (x, y) = ((x * TILE as f32) as i32, (y * TILE as f32) as i32);
        let x = match self.grounds.left[slot] {
            true => x - far,
            false => x + far,
        };
        let y = y + self.farm.below(TILE as u64 / 2) as i32;
        let outside =
            || ComfortError::conflict("You can't drop that here, face somewhere with open space.");
        Ok((
            u32::try_from(x).map_err(|_| outside())?,
            u32::try_from(y).map_err(|_| outside())?,
        ))
    }

    /// A client touches an object. Where it says that the player is does not count.
    pub(super) async fn touched(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        object_number: u32,
    ) -> ComfortResult<Arc<[u8]>> {
        let nothing = || Ok(Arc::from([]));
        let Some((player, world)) = self.here(state, slot) else {
            return nothing();
        };
        let Some(lying) = self.grounds.find(&world, object_number) else {
            // Somebody was faster. Without an answer the client would show it for ever.
            return Ok(Arc::from(&object(-2, -1, None, object_number)[..]));
        };
        let body = state.players[&player].body;
        let from = Vec2::new(body.x + body.width / 2., body.y + body.height / 2.);
        let moved = match self
            .ledger
            .pick_later(account, &world, lying.pile, from)
            .await
        {
            Ok(moved) => moved,
            Err(e) if e.kind() == ErrorKind::LimitExceeded => {
                return match self.grounds.may_tell(slot, ledger::now_ms()) {
                    true => Ok(logon::overlay(e.message()).into()),
                    false => nothing(),
                };
            }
            // Out of reach, or already taken and about to be announced.
            Err(e) if matches!(e.kind(), ErrorKind::Forbidden | ErrorKind::NotFound) => {
                return nothing()
            }
            // The client asks again as long as it touches the object.
            Err(e) if e.kind() == ErrorKind::RateLimited => return nothing(),
            Err(e) => return Err(e),
        };
        let raw = u32::try_from(lying.item.get()).unwrap_or(0);
        let name = blocks::name(raw).unwrap_or("item".into());
        self.unconfirmed.push(tools::Unconfirmed {
            ticket: moved.ticket,
            account,
            change: tools::Change::Ground {
                world,
                seen: moved.seen,
                by: player.get() as u32,
                // The client shows gems by itself.
                text: (moved.purse.is_none()).then(|| format!("Collected {} {name}.", moved.count)),
                purse: moved.purse,
            },
        });
        self.sync(state, account).await?;
        nothing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lying(pile: u64, count: u32) -> Lying {
        Lying {
            pile,
            item: ItemId::new(2).unwrap(),
            count,
            x: 100,
            y: 64,
        }
    }
    fn word(b: &[u8], at: usize) -> i32 {
        i32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }
    fn real(b: &[u8], at: usize) -> f32 {
        f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn everyone_counts_objects_the_same_way() {
        let mut g = Grounds::default();
        let w = WorldId::parse("HARBOR").unwrap();
        assert!(g.announce(&w, &Seen::New(lying(9, 1)), 7).is_none());
        g.begin(&w, vec![lying(4, 3), lying(8, 5)]);
        let new = g.announce(&w, &Seen::New(lying(9, 6)), 7).unwrap();
        assert_eq!((word(&new, 8), word(&new, 12), word(&new, 24)), (-1, 7, 2));
        assert_eq!(
            (real(&new, 20), real(&new, 28), real(&new, 32)),
            (6., 100., 64.)
        );
        // Whoever enters now sees number 3, as those who were here have counted.
        let (last, all) = g.objects(&w);
        let numbers: Vec<_> = all.iter().map(|(n, l)| (*n, l.pile)).collect();
        assert_eq!((last, numbers), (3, vec![(1, 4), (2, 8), (3, 9)]));
        let more = g.announce(&w, &Seen::Count(lying(8, 11)), 7).unwrap();
        assert_eq!((word(&more, 8), word(&more, 12)), (-3, 2));
        assert_eq!(g.find(&w, 2).unwrap().count, 11);
        let gone = g.announce(&w, &Seen::Gone(9), 7).unwrap();
        assert_eq!((word(&gone, 8), word(&gone, 24)), (7, 3));
        assert!(g.find(&w, 3).is_none() && g.announce(&w, &Seen::Gone(9), 7).is_none());
        // The number is not given out again.
        g.announce(&w, &Seen::New(lying(10, 1)), 7).unwrap();
        assert_eq!(g.objects(&w).0, 4);
        let mut map = Vec::new();
        write(&g.objects(&w), &mut map);
        assert_eq!(
            (map.len(), word(&map, 0), word(&map, 4)),
            (8 + 3 * 16, 3, 4)
        );
    }
}
