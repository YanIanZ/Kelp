//! Locks for a part of a world. The one who places a lock says who may build on the tiles around
//! it. The rules are in [`crate::worlds::Area`], the pages and packets are here.
use super::cards::{act, card, View};
use super::signs::{self, Sign};
use super::*;
use crate::building;
use crate::dialogs::{Button, ButtonKind, Dialog, Tone, Values};
use crate::worlds::{Area, Only};

/// Number, price and tiles.
pub(super) const LOCKS: [(u16, u16, usize); 4] = [
    (202, 50, 10),
    (204, 150, 48),
    (206, 400, 200),
    (BUILDERS as u16, 400, 200),
];
/// This one can allow only one of building and breaking.
const BUILDERS: u32 = 4994;
/// Of the players here, how many a page offers to add.
const OFFERED: usize = 8;
/// Access for a time lasts at most a month.
const LONGEST: u64 = 720;
static HOUR: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
fn hour() -> u64 {
    *HOUR.get_or_init(|| 3_600_000)
}
/// For tests, which cannot wait for an hour.
pub(super) fn set_hour(seconds: &str) -> ComfortResult<()> {
    let seconds = seconds.parse::<u64>().ok();
    let seconds = seconds.filter(|s| (1..=3_600).contains(s));
    let seconds = seconds
        .ok_or_else(|| ComfortError::config("KELP_QA_LOCK_HOUR has to be 1 to 3600 seconds"))?;
    let _ = HOUR.set(seconds * 1000);
    Ok(())
}
/// Tile flags: under a lock, whose tile number follows, and open for everyone.
const COVERED: u32 = 0x0002_0000;
const PUBLIC: u32 = 0x0080_0000;

pub(super) fn size(raw: u32) -> usize {
    let found = LOCKS.iter().find(|l| u32::from(l.0) == raw);
    found.map_or(0, |l| l.2)
}

/// What the page of a lock can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Set {
        open: bool,
        skips_air: bool,
        only: Option<Only>,
        limits_members: bool,
        /// Chooses the tiles anew.
        again: bool,
    },
    /// With the end of the access, if it has one.
    Add(AccountId, String, Option<u64>),
    Remove(AccountId),
    Leave,
    /// The server takes off everyone whose time is over by now.
    End(u64),
}

pub(super) fn attachment(raw: u32, area: &Area) -> signs::Attachment {
    let mut out = vec![
        3,
        if area.only == Some(Only::Building) {
            64
        } else {
            0
        },
    ];
    out.extend(crate::logon::user(&area.name).to_le_bytes());
    out.extend((area.members.len() as u32 + 1).to_le_bytes());
    // Takes the place of a member: the speed of the music, negative.
    out.extend((-100i32).to_le_bytes());
    for name in area.members.values() {
        out.extend(crate::logon::user(name).to_le_bytes());
    }
    // Everyone may enter, for any time.
    out.extend(1u32.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    debug_assert!(size(raw) > 0);
    (0x0001_0000 | if area.open { PUBLIC } else { 0 }, out)
}
/// Marks a tile as being under the lock with this number.
pub(super) fn cover((flag, bytes): signs::Attachment, lock: u16) -> signs::Attachment {
    let mut all = lock.to_le_bytes().to_vec();
    all.extend(bytes);
    (flag | COVERED, all)
}
/// The same for a finished update of a tile.
pub(super) fn cover_frame(frame: &mut Vec<u8>, lock: u16) {
    frame[66] |= (COVERED >> 16) as u8;
    frame.splice(68..68, lock.to_le_bytes());
}
/// Tells clients which tiles a lock has now.
pub(super) fn frame((x, y): (u32, u32), raw: u32, area: &Area) -> Vec<u8> {
    let mut out = vec![0; 60];
    (out[0], out[4]) = (4, 15);
    out[8..12].copy_from_slice(&crate::logon::user(&area.name).to_le_bytes());
    out[12..14].copy_from_slice(&(area.tiles.len() as u16).to_le_bytes());
    out[16] = 8;
    out[24..28].copy_from_slice(&raw.to_le_bytes());
    out[48..52].copy_from_slice(&x.to_le_bytes());
    out[52..56].copy_from_slice(&y.to_le_bytes());
    out[56..60].copy_from_slice(&(area.tiles.len() as u32 * 2).to_le_bytes());
    out.extend(area.tiles.iter().flat_map(|t| t.to_le_bytes()));
    out
}

/// What a punch tells somebody who cannot break the lock.
pub(super) fn told(raw: u32, area: &Area, account: AccountId) -> String {
    let how = match (area.open, area.members.contains_key(&account)) {
        (true, _) => "Open to public",
        (_, true) => "Access granted",
        _ => "No access",
    };
    let name = blocks::name(raw).unwrap_or("Lock".into());
    format!("{}'s {name}. ({how})", area.name)
}

fn page(
    raw: u32,
    area: &Area,
    manages: bool,
    present: &[(AccountId, String)],
    now: u64,
) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("Lock".into());
    let new = card("card.lock", &format!("Edit {name}"), raw)?;
    if !manages {
        let text = format!(
            "This lock is owned by {}, but I have access on it.",
            area.name
        );
        return new
            .text(text)
            .push_button(act("leave", "Remove My Access", Tone::Danger))
            .close_button("Cancel")
            .build();
    }
    let submit = |action: &str, label: &str| {
        Button::new(action, label, ButtonKind::Submit).tone(Tone::Primary)
    };
    let mut new = new
        .text(format!(
            "It covers {} of up to {} tiles.",
            area.tiles.len(),
            size(raw)
        ))
        .header("Access list");
    if area.members.is_empty() {
        new = new.text("Currently, you're the only one with access.");
    }
    for (n, (who, name)) in area.members.iter().enumerate() {
        let left = area.until.get(who).map(|end| end.saturating_sub(now));
        let left = left.map(|ms| match ms.div_ceil(hour()) {
            1 => " (up to an hour left)".into(),
            hours => format!(" (up to {hours} hours left)"),
        });
        let name = format!("{name}{}", left.unwrap_or_default());
        new = new.push_button(act(
            &format!("remove.{n}"),
            &format!("Remove {name}"),
            Tone::Plain,
        ));
    }
    for (n, (_, name)) in present.iter().enumerate() {
        // Sends the hours along, which a plain button does not.
        let label = format!("Add {name}");
        new = new.push_button(submit(&format!("add.{n}"), &label).tone(Tone::Plain));
    }
    if !present.is_empty() {
        new = new.number(
            "hours",
            "Hours for new people, 0 for always",
            0,
            0,
            LONGEST as i64,
        );
    }
    new = new.spacer();
    new = match raw == BUILDERS {
        true => new
            .toggle("open", "Allow anyone to Build or Break", area.open)
            .toggle("skips_air", "Ignore empty air", area.skips_air)
            .text("Anyone may only break, unless you check this:")
            .toggle(
                "building",
                "Only Allow Building!",
                area.only == Some(Only::Building),
            )
            .text("People with access can do both, unless you check this:")
            .toggle("limited", "Admins Are Limited", area.limits_members),
        false => new
            .toggle("open", "Allow anyone to Build and Break", area.open)
            .toggle("skips_air", "Ignore empty air", area.skips_air),
    };
    new.push_button(submit("again", "Re-apply lock").tone(Tone::Plain))
        .push_button(submit("save", "OK").by_default())
        .close_button("Cancel")
        .build()
}

pub(super) fn blank(raw: u32, owner: AccountId, name: &str) -> Area {
    Area {
        only: (raw == BUILDERS).then_some(Only::Breaking),
        ..Area::new(owner, name)
    }
}

/// Tiles that are not under a lock any more, as clients have to draw them.
pub(super) async fn released(
    ledger: &ledger::Ledger,
    farm: &farm::Farm,
    world: &WorldId,
    tiles: Vec<(u32, u32)>,
) -> Vec<tools::Change> {
    let now = ledger::now_ms();
    let mut out = Vec::new();
    for place in tiles {
        let Some(cell) = ledger.tile(world, place).await else {
            continue;
        };
        let there = tools::attached(ledger, farm, world, cell.fg_raw, place, now).await;
        out.push(tools::Change::Tile {
            world: world.clone(),
            place,
            frame: tools::tile_frame(place.0, place.1, cell, there.as_ref()),
            experience: 0,
            seen: Vec::new(),
        });
    }
    out
}

impl Connections {
    pub(super) fn show_lock(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        (area, manages): (Area, bool),
    ) {
        let here = |i: &usize| {
            let there = self.here(state, *i);
            there.is_some_and(|(_, world)| world == place.world)
        };
        let known = |id| id == account || id == area.owner || area.members.contains_key(&id);
        let present = (0..LIMIT).filter(here).filter_map(|i| {
            let id = self.writers[i].filter(|id| !known(*id))?;
            Some((id, self.native_names[i].clone()?))
        });
        let present: Vec<_> = present.take(OFFERED).collect();
        let dialog = page(place.raw, &area, manages, &present, ledger::now_ms());
        self.show_card(slot, dialog, View::Lock(place, area, present));
    }

    pub(super) async fn answer_lock(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        (place, area, present): (Sign, Area, Vec<(AccountId, String)>),
        (action, values): (&str, &Values),
    ) -> ComfortResult<()> {
        let number = |text: &str| {
            action
                .strip_prefix(text)
                .and_then(|n| n.parse::<usize>().ok())
        };
        let on = |name: &str| values.toggle(name).unwrap_or(false);
        let act = match action {
            "save" | "again" => Act::Set {
                open: on("open"),
                skips_air: on("skips_air"),
                only: (place.raw == BUILDERS).then(|| match on("building") {
                    true => Only::Building,
                    false => Only::Breaking,
                }),
                limits_members: on("limited"),
                again: action == "again",
            },
            "leave" => Act::Leave,
            _ => {
                let added = number("add.").and_then(|n| present.get(n));
                let gone = number("remove.").and_then(|n| area.members.keys().nth(n));
                match (added, gone) {
                    (Some((id, name)), _) => {
                        let hours = values.number("hours").unwrap_or(0);
                        let hours = u64::try_from(hours).unwrap_or(0).min(LONGEST);
                        let end = (hours > 0).then(|| ledger::now_ms() + hours * hour());
                        Act::Add(*id, name.clone(), end)
                    }
                    (_, Some(id)) => Act::Remove(*id),
                    _ => return Ok(()),
                }
            }
        };
        let away = || ComfortError::conflict("You are too far away.");
        let (player, here) = self.here(state, slot).ok_or_else(away)?;
        let (x, y) = place.place;
        let body = state.players.get(&player).ok_or_else(away)?.body;
        if here != place.world || !building::within_reach(body, x, y) {
            return Err(away());
        }
        let at = (place.place, place.raw);
        let changed = self.ledger.lock_later(account, &place.world, at, &act);
        let Some(done) = changed.await? else {
            return Ok(());
        };
        let name = blocks::name(place.raw).unwrap_or("Lock".into());
        // Whoever is added or taken off hears of it as well.
        let (told, other) = match &act {
            Act::Set { again: true, .. } => ("Area locked.".into(), None),
            Act::Set { .. } => ("Saved.".into(), None),
            Act::Add(id, who, end) => {
                let long = if end.is_some() { " for a time" } else { "" };
                let text = format!("{} gave you access to a {name}{long}.", area.name);
                let told = format!("{who} has access to the {name} now{long}.");
                (told, Some((*id, text)))
            }
            Act::Remove(id) => (
                format!("{} was removed from the {name}.", area.members[id]),
                Some((
                    *id,
                    format!("{} removed your access to a {name}.", area.name),
                )),
            ),
            Act::End(_) => return Ok(()),
            Act::Leave => ("I've removed my access!".into(), None),
        };
        let mut changes = Vec::new();
        if matches!(act, Act::Set { again: true, .. }) {
            let world = place.world.clone();
            changes = released(&self.ledger, &self.farm, &world, done.released).await;
            let frame = frame(place.place, place.raw, &done.area);
            changes.push(tools::Change::Frame { world, frame });
        }
        let there = attachment(place.raw, &done.area);
        changes.push(tools::Change::Tile {
            world: place.world,
            place: place.place,
            frame: tools::tile_frame(x, y, done.cell, Some(&there)),
            experience: 0,
            seen: Vec::new(),
        });
        changes.push(tools::Change::Answer(told));
        let mut all: Vec<_> = changes.into_iter().map(|c| (account, c)).collect();
        all.extend(other.map(|(id, text)| (id, tools::Change::Answer(text))));
        self.unconfirmed
            .extend(all.into_iter().map(|(account, change)| tools::Unconfirmed {
                ticket: done.ticket,
                account,
                change,
            }));
        Ok(())
    }

    /// Ends the access of members whose time is over. If the store is busy, a second later.
    pub(super) async fn end_access(&mut self, now: u64) {
        for (world, at, owner) in self.ledger.outdated(now).await {
            let Some(signs::Words::Lock(old)) = self.ledger.words(&world, at.0).await else {
                continue;
            };
            let end = Act::End(now);
            let Ok(Some(done)) = self.ledger.lock_later(owner, &world, at, &end).await else {
                continue;
            };
            let there = attachment(at.1, &done.area);
            let (x, y) = at.0;
            let tile = tools::Change::Tile {
                world,
                place: at.0,
                frame: tools::tile_frame(x, y, done.cell, Some(&there)),
                experience: 0,
                seen: Vec::new(),
            };
            let name = blocks::name(at.1).unwrap_or("Lock".into());
            let mut all = vec![(owner, tile)];
            for who in old.over(now) {
                let text = format!("Your access to a {name} of {} has ended.", old.name);
                all.push((who, tools::Change::Answer(text)));
                let text = format!(
                    "{}'s access to the {name} has ended.",
                    old.members.get(&who).map_or("Somebody", String::as_str)
                );
                all.push((owner, tools::Change::Answer(text)));
            }
            let ticket = done.ticket;
            self.unconfirmed
                .extend(all.into_iter().map(|(account, change)| tools::Unconfirmed {
                    ticket,
                    account,
                    change,
                }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::signs::Words;
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }
    fn area() -> Area {
        let mut area = blank(202, who(1), "Alpha");
        area.members.insert(who(2), "Bravo".into());
        area.members.insert(who(4), "Delta".into());
        area.until.insert(who(4), 2 * 3_600_000);
        area.tiles = vec![5, 300];
        area
    }

    #[test]
    fn clients_get_the_owner_the_members_and_the_tiles() {
        let area = area();
        let (flag, bytes) = attachment(202, &area);
        assert_eq!(
            (flag, bytes.len()),
            (0x0001_0000, 2 + 4 + 4 + 4 + 4 + 4 + 8)
        );
        assert_eq!(bytes[2..6], crate::logon::user("`2alpha``").to_le_bytes());
        assert_eq!(bytes[6..10], [3, 0, 0, 0]);
        let frame = frame((3, 4), 202, &area);
        assert_eq!(
            (frame[4], frame.len(), &frame[60..]),
            (15, 64, &[5, 0, 44, 1][..])
        );
        // Two hundred tiles still fit into one packet for everybody.
        assert!(60 + 2 * LOCKS.iter().map(|l| l.2).max().unwrap() <= 512);
        let wall = TileCell {
            bg_raw: 14,
            ..TileCell::AIR
        };
        let mut covered = tools::tile_frame(1, 2, wall, Some(&(0x0001_0000, vec![2, 0, 0])));
        cover_frame(&mut covered, 0x0102);
        assert_eq!(covered[64..73], [0, 0, 3, 0, 2, 1, 2, 0, 0]);
        let same = cover((0x0001_0000, vec![2, 0, 0]), 0x0102);
        assert_eq!(same, (0x0003_0000, vec![2, 1, 2, 0, 0]));
        assert_eq!(
            Words::read(&Words::Lock(area.clone()).detail()),
            Some(Words::Lock(area))
        );
    }

    #[test]
    fn the_page_depends_on_who_looks() {
        let shown = |raw, manages| {
            let present = [(who(3), "Charlie".to_owned())];
            let dialog = page(raw, &area(), manages, &present, 1).unwrap();
            NativeRenderer.render(&dialog, "t").unwrap()
        };
        let (own, other, builders) = (shown(202, true), shown(202, false), shown(4994, true));
        assert!(
            own.contains("Remove Bravo") && own.contains("Add Charlie"),
            "{own}"
        );
        assert!(own.contains("Remove Delta (up to 2 hours left)") && own.contains("Hours for new"));
        assert!(!own.contains("Only Allow Building"));
        assert!(builders.contains("Only Allow Building"));
        assert!(
            other.contains("Remove My Access") && !other.contains("Bravo"),
            "{other}"
        );
        assert_eq!(told(202, &area(), who(3)), "Alpha's Lock. (No access)");
    }
}
