//! Legacy client initialization using an explicitly supplied local item catalog.
use crate::listener::effects::Mood;
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

const MAX_CATALOG: u64 = 8 * 1024 * 1024;

pub(crate) struct Catalog {
    pub(crate) checksum: u32,
    pub(crate) packet: std::sync::Arc<[u8]>,
}

impl Catalog {
    /// The item file as it was read.
    pub(crate) fn items(&self) -> &[u8] {
        &self.packet[60..]
    }
}

pub(crate) fn load_catalog(path: &Path) -> io::Result<Catalog> {
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || !(6..=MAX_CATALOG).contains(&metadata.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid QA catalog",
        ));
    }
    let mut catalog = Vec::new();
    file.take(MAX_CATALOG + 1).read_to_end(&mut catalog)?;
    if catalog.len() as u64 != metadata.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "QA catalog changed during read",
        ));
    }
    let checksum = catalog.iter().fold(0x5555_5555_u32, |sum, byte| {
        sum.rotate_left(5).wrapping_add(u32::from(*byte))
    });
    Ok(Catalog {
        checksum,
        packet: catalog_packet(&catalog).into(),
    })
}

fn catalog_packet(catalog: &[u8]) -> Vec<u8> {
    let mut packet = vec![0; 60];
    packet[0] = 4;
    packet[4] = 16;
    packet[16] = 8;
    packet[56..60].copy_from_slice(&(catalog.len() as u32).to_le_bytes());
    packet.extend_from_slice(catalog);
    packet
}

pub(crate) fn acceptance(protocol: u32, catalog: u32, cdn: Option<&str>) -> Vec<u8> {
    let prefix = match cdn {
        Some(_) => format!("cache/gtps-v26-{catalog}/"),
        None => "cache/".to_owned(),
    };
    let properties = format!(
        r#"proto={protocol}|choosemusic=|active_holiday=0|wing_week_day=0|ubi_week_day=0|server_tick=0|game_theme=growtopia|clash_active=0|isPayingUser=0|enableInventoryTab=1|bigBackpack=1|{BOOK}|m_clientBits=|eventButtons={{"EventButtonData":[]}}"#
    );
    variant(&[
        Argument::Text("OnSuperMainStartAcceptLogonHrdxs47254722215a"),
        Argument::Unsigned(catalog),
        Argument::Text(cdn.unwrap_or("ubistatic-a.akamaihd.net")),
        Argument::Text(&prefix),
        Argument::Text(""),
        Argument::Text(&properties),
    ])
}

enum Argument<'a> {
    Text(&'a str),
    /// The same on the wire, without being a text.
    Bytes(&'a [u8]),
    Unsigned(u32),
    Signed(i32),
    Balance(i64),
    Vector([f32; 3]),
    Point(f32, f32),
    Float(f32),
}

fn variant(arguments: &[Argument<'_>]) -> Vec<u8> {
    let mut packet = vec![0; 61];
    packet[0] = 4;
    packet[4] = 1;
    packet[8..12].copy_from_slice(&(-1i32).to_le_bytes());
    packet[16] = 8;
    packet[60] = arguments.len() as u8;
    for (index, value) in arguments.iter().enumerate() {
        packet.push(index as u8);
        match value {
            Argument::Unsigned(value) => {
                packet.push(5);
                packet.extend_from_slice(&value.to_le_bytes());
            }
            Argument::Point(x, y) => {
                packet.push(3);
                packet.extend_from_slice(&x.to_le_bytes());
                packet.extend_from_slice(&y.to_le_bytes());
            }
            Argument::Float(value) => {
                packet.push(1);
                packet.extend_from_slice(&value.to_le_bytes());
            }
            Argument::Balance(value) => {
                packet.push(10);
                packet.extend_from_slice(&value.to_le_bytes());
            }
            Argument::Vector(v) => {
                packet.push(4);
                for value in v {
                    packet.extend_from_slice(&value.to_le_bytes());
                }
            }
            Argument::Signed(value) => {
                packet.push(9);
                packet.extend_from_slice(&value.to_le_bytes());
            }
            Argument::Bytes(value) => {
                packet.push(2);
                packet.extend_from_slice(&(value.len() as u32).to_le_bytes());
                packet.extend_from_slice(value);
            }
            Argument::Text(value) => {
                packet.push(2);
                packet.extend_from_slice(&(value.len() as u32).to_le_bytes());
                packet.extend_from_slice(value.as_bytes());
            }
        }
    }
    let length = (packet.len() - 60) as u32;
    packet[56..60].copy_from_slice(&length.to_le_bytes());
    packet
}

pub(crate) mod directory;

pub(crate) fn failed_entry() -> Vec<u8> {
    variant(&[Argument::Text("OnFailedToEnterWorld")])
}

/// Tells a client to connect again with a token, which moves its login there.
pub(crate) fn redirect(to: std::net::SocketAddrV4, token: &str, name: &str) -> Vec<u8> {
    use Argument::{Signed, Text};
    variant(&[
        Text("OnSendToServer"),
        Signed(to.port().into()),
        Signed(0),
        Signed(0),
        Text(&format!("{}|0|H1.{token}", to.ip())),
        Signed(1),
        Text(name),
    ])
}

/// The verified name, and what the client may keep to log in again without a form.
pub(crate) fn account_identity(name: &str, resume: &str) -> Vec<u8> {
    variant(&[
        Argument::Text("SetHasGrowID"),
        Argument::Signed(1),
        Argument::Text(name),
        Argument::Text(resume),
    ])
}

/// Every account here is registered and verified. This only changes what the client
/// shows, never what it may do.
pub(crate) fn account_secured() -> Vec<u8> {
    variant(&[Argument::Text("SetHasAccountSecured"), Argument::Signed(1)])
}

pub(crate) fn ordered_packets(packets: &[&[u8]]) -> Vec<u8> {
    let mut reply = Vec::new();
    reply.extend_from_slice(b"KLP3");
    for packet in packets {
        reply.extend_from_slice(&(packet.len() as u32).to_le_bytes());
        reply.extend_from_slice(packet);
    }
    reply
}

/// The same reply with one more packet at its end.
pub(crate) fn followed(reply: &[u8], packet: &[u8]) -> Vec<u8> {
    if !reply.starts_with(b"KLP3") {
        return ordered_packets(&[reply, packet]);
    }
    let mut reply = reply.to_vec();
    reply.extend_from_slice(&(packet.len() as u32).to_le_bytes());
    reply.extend_from_slice(packet);
    reply
}

/// Clients stop and zoom in at a door. This lets the player move again and zooms out.
pub(crate) fn release(player: u32) -> [Vec<u8>; 2] {
    let mut thaw = variant(&[Argument::Text("OnSetFreezeState"), Argument::Signed(0)]);
    thaw[8..12].copy_from_slice(&player.to_le_bytes());
    let zoom = variant(&[
        Argument::Text("OnZoomCamera"),
        Argument::Float(10_000.),
        Argument::Signed(1_000),
    ]);
    [thaw, zoom]
}

pub(crate) fn dialog(text: &str) -> Vec<u8> {
    variant(&[Argument::Text("OnDialogRequest"), Argument::Text(text)])
}

/// Opens a window that clients have themselves.
pub(crate) fn window(name: &str) -> Vec<u8> {
    variant(&[Argument::Text("OnDialogRequestRML"), Argument::Text(name)])
}
/// Blocks in the seed diary of the client. The second part is whether their seed was planted.
pub(crate) fn book(blocks: impl Iterator<Item = (u16, bool)>) -> Vec<u8> {
    let entry = |(id, planted): (u16, bool)| (id | u16::from(planted) << 15).to_le_bytes();
    blocks.flat_map(entry).collect()
}
pub(crate) fn seed_diary(book: &[u8]) -> Vec<u8> {
    variant(&[Argument::Text("OnSendSeedDiaryData"), Argument::Bytes(book)])
}
/// The checksum with which clients compare files and the seed diary.
pub(crate) fn checksum(bytes: &[u8]) -> u32 {
    let add = |h: u32, b: &u8| h.rotate_left(5).wrapping_add(u32::from(*b));
    bytes.iter().fold(0x5555_5555, add)
}
const BOOK: &str = "seed_diary_hash=0000000000";
/// The answer to a login with the checksum of this player's seed diary in its place.
pub(crate) fn with_book(acceptance: &[u8], checksum: u32) -> Vec<u8> {
    let mut all = acceptance.to_vec();
    let place = all.windows(BOOK.len()).position(|w| w == BOOK.as_bytes());
    if let Some(at) = place {
        let text = format!("seed_diary_hash={checksum:010}");
        all[at..at + BOOK.len()].copy_from_slice(text.as_bytes());
    }
    all
}
/// Pearls and Grow Vouchers, which Kelp does not have. The original says so at every login.
pub(crate) fn pearls() -> Vec<u8> {
    variant(&[
        Argument::Text("OnSetPearl"),
        Argument::Signed(0),
        Argument::Signed(1),
    ])
}
pub(crate) fn vouchers() -> Vec<u8> {
    variant(&[Argument::Text("OnSetVouchers"), Argument::Signed(0)])
}

pub(crate) fn store_page(text: &str) -> Vec<u8> {
    variant(&[Argument::Text("OnStoreRequest"), Argument::Text(text)])
}
pub(crate) fn purchase_result(text: &str) -> Vec<u8> {
    variant(&[
        Argument::Text("OnStorePurchaseResult"),
        Argument::Text(text),
    ])
}
pub(crate) fn credits(balance: i32) -> Vec<u8> {
    variant(&[
        Argument::Text("OnSetBux"),
        Argument::Balance(balance.into()),
        Argument::Signed(0),
        Argument::Signed(0),
        Argument::Vector([0.; 3]),
    ])
}

/// Opens the client's trade window with a player.
pub(crate) fn start_trade(name: &str, player: i32) -> Vec<u8> {
    variant(&[
        Argument::Text("OnStartTrade"),
        Argument::Text(name),
        Argument::Signed(player),
    ])
}
/// What one side offers, and whether it has accepted.
pub(crate) fn trade_status(player: i32, name: &str, body: &str) -> Vec<u8> {
    variant(&[
        Argument::Text("OnTradeStatus"),
        Argument::Signed(player),
        Argument::Text(""),
        Argument::Text(&format!("`o{name}'s offer.``")),
        Argument::Text(body),
    ])
}
pub(crate) fn end_trade() -> Vec<u8> {
    variant(&[Argument::Text("OnForceTradeEnd")])
}
/// An effect of the client at a place in tiles.
pub(crate) fn particle(effect: i32, x: f32, y: f32) -> Vec<u8> {
    variant(&[
        Argument::Text("OnParticleEffect"),
        Argument::Signed(effect),
        Argument::Point(x * 32., y * 32.),
    ])
}
/// Words above a player.
pub(crate) fn bubble(player: i32, text: &str) -> Vec<u8> {
    variant(&[
        Argument::Text("OnTalkBubble"),
        Argument::Signed(player),
        Argument::Text(text),
        Argument::Signed(0),
        Argument::Signed(0),
    ])
}
/// Lets a player do something, like `/dance`.
pub(crate) fn acts(player: u32, what: &str) -> Vec<u8> {
    let mut packet = variant(&[Argument::Text("OnAction"), Argument::Text(what)]);
    packet[8..12].copy_from_slice(&player.to_le_bytes());
    packet
}
/// A line in the middle of the screen for a moment.
pub(crate) fn overlay(text: &str) -> Vec<u8> {
    variant(&[Argument::Text("OnTextOverlay"), Argument::Text(text)])
}
/// A sound of the client at the place of a player.
pub(crate) fn sound(player: i32, file: &str) -> Vec<u8> {
    let mut packet = variant(&[Argument::Text("OnPlayPositioned"), Argument::Text(file)]);
    packet[8..12].copy_from_slice(&player.to_le_bytes());
    packet
}

/// The weather that clients draw. Zero is the ordinary one.
pub(crate) fn weather(number: u8) -> Vec<u8> {
    variant(&[
        Argument::Text("OnSetCurrentWeather"),
        Argument::Signed(number.into()),
    ])
}

pub(crate) fn console(text: &str) -> Vec<u8> {
    variant(&[Argument::Text("OnConsoleMessage"), Argument::Text(text)])
}

pub(crate) fn inventory_frame(
    inv: &comfort::prelude::Inventory,
) -> comfort::prelude::ComfortResult<Vec<u8>> {
    let bad = || comfort::prelude::ComfortError::validation("inventory wire bounds");
    let mut slots = Vec::with_capacity(inv.slots().len());
    for slot in inv.slots() {
        slots.push(match slot {
            Some(stack) => (
                u16::try_from(stack.item_id.get()).map_err(|_| bad())?,
                u8::try_from(stack.count).map_err(|_| bad())?,
            ),
            None => (0, 0),
        });
    }
    bag_frame(&slots).ok_or_else(bad)
}

/// All slots of a bag, empty ones as zeros. Clients read this form only because
/// [`acceptance`] announces `bigBackpack`. Without that they show an empty bag.
pub(crate) fn bag_frame(slots: &[(u16, u8)]) -> Option<Vec<u8>> {
    let capacity = u16::try_from(slots.len()).ok().filter(|n| *n <= 512)?;
    let mut frame = vec![0; 60];
    frame[0] = 4;
    frame[4] = 9;
    frame[8..12].copy_from_slice(&(-1i32).to_le_bytes());
    frame[16] = 8;
    frame.push(1);
    frame.extend_from_slice(&u32::from(capacity).to_le_bytes());
    frame.extend_from_slice(&capacity.to_le_bytes());
    for (item, count) in slots {
        frame.extend_from_slice(&item.to_le_bytes());
        frame.extend_from_slice(&[*count, 0]);
    }
    frame.extend_from_slice(&[0; 3]);
    let length = (frame.len() - 60) as u32;
    frame[56..60].copy_from_slice(&length.to_le_bytes());
    Some(frame)
}

pub(crate) fn world_entry(
    world: &comfort::prelude::WorldInstance,
    player: u32,
    (account_name, badge): (&str, bool),
    (x, y): (f32, f32),
    inventory: &comfort::prelude::Inventory,
    (attachments, objects, outfit, mood, sky): (
        &crate::listener::Attachments,
        &crate::listener::Objects,
        &crate::inventory::Outfit,
        &Mood,
        u8,
    ),
) -> comfort::prelude::ComfortResult<Vec<u8>> {
    use comfort::prelude::ComfortError;
    let (width, height) = (world.width_tiles(), world.height_tiles());
    let count = width
        .checked_mul(height)
        .filter(|count| *count <= 65_536)
        .ok_or_else(|| ComfortError::limit_exceeded("QA world tile count"))?;
    let name = world.id.as_str();
    let mut map = vec![0; 60];
    map[0] = 4;
    map[4] = 4;
    map[16] = 8;
    map.extend_from_slice(&[21, 0, 0, 0, 0, 0, name.len() as u8, 0]);
    map.extend_from_slice(name.as_bytes());
    for value in [width, height, count] {
        map.extend_from_slice(&value.to_le_bytes());
    }
    map.extend_from_slice(&[0; 5]);
    for ty in 0..height {
        for tx in 0..width {
            let tile = world
                .get_tile(tx, ty)
                .ok_or_else(|| ComfortError::validation("missing world tile"))?;
            let fg = u16::try_from(tile.fg_raw)
                .map_err(|_| ComfortError::validation("invalid world item"))?;
            map.extend_from_slice(&fg.to_le_bytes());
            map.extend_from_slice(&tile.bg_raw.to_le_bytes());
            let look = crate::listener::decor::drawn(tile.flags);
            if tile.fg_raw == crate::listener::terrain::EXIT {
                map.extend_from_slice(&0x0001_0000u32.to_le_bytes());
                map.extend_from_slice(b"\x01\x04\x00EXIT\x00");
            } else if let Some((flag, bytes)) = attachments.get(&(tx, ty)) {
                map.extend_from_slice(&(flag | look).to_le_bytes());
                map.extend_from_slice(bytes);
            } else {
                map.extend_from_slice(&look.to_le_bytes());
            }
        }
    }
    map.extend_from_slice(&[0; 12]);
    crate::listener::write_objects(objects, &mut map);
    map.extend_from_slice(&[0; 12]);
    let length = (map.len() - 60) as u32;
    map[56..60].copy_from_slice(&length.to_le_bytes());
    let spawn = avatar(player, account_name, x, y, true);
    // How many are here is told by `greeting`.
    let notice = console("Use the EXIT door to return to world selection.");
    let look = look(player, outfit, mood, badge);
    let flags = features();
    let bag = inventory_frame(inventory)?;
    // The bag comes before the map. After it, the stock client showed empty slots.
    let sky = (sky != 0).then(|| weather(sky));
    let mut all = vec![&bag[..], &map];
    // The map has the ordinary weather, so any other comes behind it.
    all.extend(sky.as_deref());
    all.extend([&flags[..], &spawn]);
    all.extend(look.iter().map(Vec::as_slice));
    all.push(&notice);
    Ok(ordered_packets(&all))
}

/// Functions of the client that are switched on, as Wureta sends them. A client without
/// this list stays in the tutorial for new players, which locks the bag.
pub(crate) fn features() -> Vec<u8> {
    variant(&[
        Argument::Text("OnSetFeatureEnableFlags"),
        Argument::Text("DwUOCggNCREEDBADDwIGAQ=="),
    ])
}

/// Skin and everything that is worn.
fn clothes(player: u32, outfit: &crate::inventory::Outfit, mood: &Mood) -> Vec<u8> {
    const SKIN: u32 = 0x8295_c3ff;
    const SHADOW: u32 = 0x6464_6496;
    let skin = mood
        .skin
        .unwrap_or_else(|| match crate::listener::abilities::of(outfit).shadow {
            true => SHADOW,
            false => mood.own.skin.unwrap_or(SKIN),
        });
    let three =
        |at: usize| Argument::Vector([outfit[at], outfit[at + 1], outfit[at + 2]].map(f32::from));
    let mut clothes = variant(&[
        Argument::Text("OnSetClothing"),
        three(0),
        three(3),
        three(6),
        Argument::Unsigned(skin),
        Argument::Vector([0.; 3]),
    ]);
    clothes[8..12].copy_from_slice(&player.to_le_bytes());
    clothes
}

/// Flag and badges beside a name.
pub(crate) fn country(player: u32, badge: bool) -> Vec<u8> {
    let state = match badge {
        true => "us|showGuild|maxLevel",
        false => "us|showGuild",
    };
    let mut packet = variant(&[Argument::Text("OnCountryState"), Argument::Text(state)]);
    packet[8..12].copy_from_slice(&player.to_le_bytes());
    packet
}

/// Another name above an avatar that is already there.
pub(crate) fn renamed(player: u32, name: &str) -> Vec<u8> {
    let style = wrench_style(player);
    let mut packet = variant(&[
        Argument::Text("OnNameChanged"),
        Argument::Text(name),
        Argument::Text(&style),
    ]);
    packet[8..12].copy_from_slice(&player.to_le_bytes());
    packet
}

/// Clothes and effects of an avatar and what they let it do.
pub(crate) fn dressed(player: u32, outfit: &crate::inventory::Outfit, mood: &Mood) -> [Vec<u8>; 2] {
    /// Reach for building and for punching, without a bonus.
    const REACH: u8 = 128;
    const WINGS: u32 = 1 << 1;
    let able = crate::listener::abilities::of(outfit);
    let mut state = vec![0; 61];
    (state[0], state[4], state[5]) = (4, 20, able.picture);
    (state[6], state[7]) = (REACH, REACH + able.far);
    state[8..12].copy_from_slice(&player.to_le_bytes());
    let bits = mood.bits | if able.wings { WINGS } else { 0 };
    state[24..28].copy_from_slice(&bits.to_le_bytes());
    let own = [
        (12, mood.own.pupils),
        (48, mood.own.hair),
        (52, mood.own.eyes),
    ];
    for (at, color) in own {
        state[at..at + 4].copy_from_slice(&color.unwrap_or(0).to_le_bytes());
    }
    // Speed in water, acceleration, force of a punch, speed, gravity.
    for (at, value) in [
        (20, 125f32),
        (28, 1200.),
        (32, able.force),
        (36, able.speed),
        (40, mood.gravity.unwrap_or(able.gravity)),
    ] {
        state[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    [clothes(player, outfit, mood), state]
}

/// Country, badges, skin and abilities of an avatar. Without them clients draw it gray.
pub(crate) fn look(
    player: u32,
    outfit: &crate::inventory::Outfit,
    mood: &Mood,
    badge: bool,
) -> [Vec<u8>; 5] {
    let [clothes, state] = dressed(player, outfit, mood);
    let named = |arguments: &[Argument<'_>]| {
        let mut packet = variant(arguments);
        packet[8..12].copy_from_slice(&player.to_le_bytes());
        packet
    };
    // Six means that no badge of a job is worn.
    [
        named(&[Argument::Text("OnFlagMay2019"), Argument::Signed(0)]),
        country(player, badge),
        named(&[
            Argument::Text("OnSetRoleSkinsAndIcons"),
            Argument::Signed(6),
            Argument::Signed(6),
            Argument::Signed(0),
        ]),
        clothes,
        state,
    ]
}

pub(crate) fn reposition(player: u32, x: f32, y: f32) -> Vec<u8> {
    let mut packet = variant(&[
        Argument::Text("OnSetPos"),
        Argument::Point(x * 32., y * 32.),
    ]);
    packet[8..12].copy_from_slice(&player.to_le_bytes());
    packet
}

/// Clients show the checkpoint with this tile number as the one that counts.
pub(crate) fn respawns_at(player: u32, tile: u32) -> Vec<u8> {
    let mut packet = variant(&[
        Argument::Text("SetRespawnPos"),
        Argument::Signed(i32::try_from(tile).unwrap_or(0)),
    ]);
    packet[8..12].copy_from_slice(&player.to_le_bytes());
    packet
}

pub(crate) fn remove_avatar(player: u32) -> Vec<u8> {
    variant(&[
        Argument::Text("OnRemove"),
        Argument::Text(&format!("netID|{player}\n")),
        Argument::Text("pId|1\n"),
    ])
}

/// The wrench above a name, without any decoration.
fn wrench_style(player: u32) -> String {
    format!(
        r#"{{"PlayerWorldID":{player},"TitleTexture":"","TitleTextureCoordinates":"","WrenchCustomization":{{"WrenchForegroundCanRotate":false,"WrenchForegroundID":-1,"WrenchIconID":-1}}}}"#
    )
}

/// The number by which clients know the owner of a lock and compare it with their own player. It
/// is the same after every login. Names count without colors and capitals.
pub(crate) fn user(name: &str) -> u32 {
    let mut skip = false;
    let plain = name.bytes().filter(|b| {
        let code = std::mem::take(&mut skip);
        skip = *b == b'`' && !code;
        !skip && !code
    });
    let hash = plain.fold(0x811c_9dc5u32, |h, b| {
        (h ^ u32::from(b.to_ascii_lowercase())).wrapping_mul(0x0100_0193)
    });
    // Positive, because clients read it with a sign.
    (hash & 0x7fff_ffff).max(1)
}

pub(crate) fn avatar(player: u32, account_name: &str, x: f32, y: f32, local: bool) -> Vec<u8> {
    variant(&[
        Argument::Text("OnSpawn"),
        Argument::Text(&format!(
            "spawn|avatar\nnetID|{player}\nuserID|{}\ncolrect|0|0|20|30\nposXY|{}|{}\nname|{account_name}\ntitleIcon|{}\ncountry|us\ninvis|0\nmstate|0\nsmstate|0\nonlineID|{}",
            user(account_name), (x * 32.0) as i32, (y * 32.0).round() as i32, wrench_style(player), if local { "\ntype|local" } else { "" },
        )),
    ])
}

#[cfg(test)]
mod tests {
    #[test]
    fn accepted_qa_destinations_are_unambiguous() {
        for name in ["KELP", "START", "kelp", "Start", "Island42", "123"] {
            assert!(super::directory::destination(&format!(
                "action|join_request\nname|{name}\nflag|0"
            ))
            .is_some());
        }
        for invalid in ["", "name|", "name|OTHER", "name|KELP\nname|START"] {
            assert!(super::directory::destination(invalid).is_none());
        }
        assert!(super::failed_entry()[67..].starts_with(b"OnFailedToEnterWorld"));
    }

    #[test]
    fn account_identity_includes_name_but_no_reusable_credential() {
        let packet = super::account_identity("nemoqa", "");
        assert_eq!(packet[60], 4);
        assert!(packet.windows(6).any(|part| part == b"nemoqa"));
        assert_eq!(&packet[packet.len() - 6..], &[3, 2, 0, 0, 0, 0]);
    }

    #[test]
    fn catalog_packet_contains_unmodified_payload() {
        let packet = super::catalog_packet(b"test catalog");
        assert_eq!((packet[0], packet[4], packet[16]), (4, 16, 8));
        assert_eq!(&packet[56..60], &12u32.to_le_bytes());
        assert_eq!(&packet[60..], b"test catalog");
    }

    #[test]
    fn acceptance_packet_fits_ipc_and_uses_variant_contract() {
        let response = super::acceptance(230, 0x12345678, Some("localhost"));
        assert!(response.len() <= 8196);
        assert_eq!(&response[..5], &[4, 0, 0, 0, 1]);
        assert_eq!(
            u32::from_le_bytes(response[56..60].try_into().unwrap()) as usize,
            response.len() - 60
        );
        assert_eq!(response[60], 6);
        let first = b"OnSuperMainStartAcceptLogonHrdxs47254722215a";
        assert_eq!(&response[67..67 + first.len()], first);
        assert_eq!(
            &response[67 + first.len()..73 + first.len()],
            &[1, 5, 0x78, 0x56, 0x34, 0x12]
        );
        // An empty diary has this checksum, and the packet keeps its length.
        assert_eq!(super::checksum(b""), 0x5555_5555);
        let own = super::with_book(&response, 1431655765);
        assert_eq!(own.len(), response.len());
        let text = b"|seed_diary_hash=1431655765|";
        assert!(own.windows(text.len()).any(|w| w == text));
    }
}
