//! Colors of a player that stay: the skin, which clients offer in their options, and hair and
//! eyes, which are dyed a little with every use. They are stored beside the clothes.
use super::records::Follow;
use super::*;
use crate::inventory::Colors;
use crate::logon;

/// The tones that clients offer to everyone, from dark to light.
const SKINS: [u32; 8] = [
    0x505c_78ff,
    0x6472_96ff,
    0x788a_b4ff,
    0x8295_c3ff,
    0x96ac_e1ff,
    0xaac3_ffff,
    0xb4ce_ffff,
    0xc8e5_ffff,
];

const BATHTUB: u32 = 230;
pub(super) const MIRROR: u16 = 5468;
pub(super) const MIRROR_PRICE: u16 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Hair,
    Eyes,
    Pupils,
}
use Part::*;
/// How much red, green and blue a use adds.
type Step = [i16; 3];

#[rustfmt::skip]
const DYES: [(u16, Part, Step); 15] = [
    (3822, Hair, [16, -16, -16]), (3824, Hair, [-16, 16, -16]), (3826, Hair, [-16, -16, 16]),
    (3828, Hair, [-16; 3]), (3830, Hair, [32; 3]),
    (5458, Eyes, [16, -16, -16]), (5460, Eyes, [-16, 16, -16]), (5462, Eyes, [-16, -16, 16]),
    (5464, Eyes, [-16; 3]), (5466, Eyes, [32; 3]),
    (6760, Pupils, [32, -16, -16]), (6762, Pupils, [-16, 32, -16]), (6764, Pupils, [-16, -16, 32]),
    (6766, Pupils, [-32; 3]), (6768, Pupils, [32; 3]),
];
/// What the store sells, and for how many gems a pack.
#[rustfmt::skip]
pub(super) const SHELF: [(u16, u16); 15] = [
    (3822, 20), (3824, 20), (3826, 20), (3828, 25), (3830, 10),
    (5458, 20), (5460, 20), (5462, 20), (5464, 25), (5466, 10),
    (6760, 30), (6762, 30), (6764, 30), (6766, 35), (6768, 15),
];

pub(super) fn is_dye(raw: u32) -> bool {
    DYES.iter().any(|d| u32::from(d.0) == raw)
}
pub(super) fn goods() -> impl Iterator<Item = u16> {
    DYES.iter().map(|d| d.0)
}

/// Clients keep red, green and blue in the bytes behind the first one. White is as it was.
fn dyed(old: Option<u32>, step: Step) -> Option<u32> {
    let mut bytes = old.unwrap_or(u32::MAX).to_le_bytes();
    for (byte, add) in bytes[1..].iter_mut().zip(step) {
        *byte = (i16::from(*byte) + add).clamp(0, 255) as u8;
    }
    Some(u32::from_le_bytes(bytes)).filter(|c| *c != u32::MAX)
}

/// The colors after a use of a dye, or why it changes nothing.
fn after(old: Colors, dye: u16) -> std::result::Result<Colors, &'static str> {
    let found = DYES.iter().find(|d| d.0 == dye);
    let (_, part, step) = *found.ok_or("That colors nothing.")?;
    let mut new = old;
    let clean = step == [32; 3];
    let place = match part {
        Hair => &mut new.hair,
        Eyes => &mut new.eyes,
        Pupils => &mut new.pupils,
    };
    let next = dyed(*place, step);
    if next == *place {
        return Err(match (part, clean) {
            (Hair, true) => "Your hair is already clean!",
            (Hair, false) => "Your hair is already that color!",
            (Eyes, true) => "Your eyes are already clean!",
            (Eyes, false) => "Your eyes are already that color!",
            (Pupils, true) => "Your lenses are already clean!",
            (Pupils, false) => "Your pupils are already that color!",
        });
    }
    *place = next;
    Ok(new)
}

/// What the picker of clients sends, as a number with or without a sign.
fn picked(text: &str) -> Option<u32> {
    let value = dialogs::field(text, "color").or_else(|| dialogs::field(text, "id"))?;
    let signed = || Some(value.parse::<i32>().ok()? as u32);
    let color = value.parse().ok().or_else(signed)?;
    SKINS.contains(&color).then_some(color)
}

impl Connections {
    pub(super) fn colors_of(&self, account: AccountId) -> Colors {
        self.hub.looks.newest().colors(account)
    }

    /// Stores other colors of a player and shows them.
    fn recolor(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        colors: Colors,
    ) -> ComfortResult<()> {
        let mut next = self.hub.looks.newest().clone();
        next.color(account, colors);
        let then = Follow {
            account: Some(account),
            ..Follow::default()
        };
        self.hub.looks.change(next, then)?;
        self.redraw(state, slot);
        Ok(())
    }

    /// The player chose a skin. Any other color than those of the picker is ignored.
    pub(super) fn pick_skin(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        text: &str,
    ) -> ComfortResult<()> {
        let old = self.colors_of(account);
        let skin = picked(text);
        if skin.is_none() || skin == old.skin {
            return Ok(());
        }
        self.recolor(state, slot, account, Colors { skin, ..old })
    }

    /// Uses a dye on oneself, at the right place.
    pub(super) async fn dye(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        dye: u16,
        (x, y): (u32, u32),
    ) -> ComfortResult<()> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        if self.deal_of(account).is_some() {
            return refuse("Finish your trade first.");
        }
        let missing = || ComfortError::not_found("player");
        let (player, world) = self.here(state, slot).ok_or_else(missing)?;
        let body = state.players.get(&player).ok_or_else(missing)?.body;
        if !crate::building::overlaps(body, x, y) {
            return refuse("(Must be used on yourself)");
        }
        let tile = state.worlds.get(&world).and_then(|w| w.get_tile(x, y));
        let front = tile.ok_or_else(missing)?.fg_raw;
        let hair = DYES.iter().any(|d| d.0 == dye && d.1 == Hair);
        if hair && front != BATHTUB {
            return refuse("You'll make a huge mess if you do that outside the Bathtub!");
        }
        if !hair && front != u32::from(MIRROR) {
            let why =
                "You'd better do that in front of a Bathroom Mirror or you'll poke your eye out!";
            return refuse(why);
        }
        let new = after(self.colors_of(account), dye).map_err(ComfortError::conflict)?;
        let ticket = self.ledger.trash_later(account, (dye.into(), 1)).await?;
        self.sync(state, account).await?;
        self.recolor(state, slot, account, new)?;
        let told = match (hair, dye) {
            (true, 3830) => "Your hair got cleaner!",
            (true, _) => "You dyed your hair!",
            _ => "Your eyes look different!",
        };
        if hair {
            self.show(state, &world, &logon::acts(player.get() as u32, "/shower"));
        }
        self.unconfirmed.push(tools::Unconfirmed {
            ticket,
            account,
            change: tools::Change::Bag(told.into()),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dyes_add_up_until_nothing_is_left_to_change() {
        let mut colors = Colors::default();
        for _ in 0..16 {
            colors = after(colors, 3822).unwrap();
        }
        // Alpha, red, green, blue from the lowest byte on.
        assert_eq!(colors.hair, Some(0x0000_ffff));
        assert!(after(colors, 3822).unwrap_err().contains("already that"));
        assert_eq!((colors.eyes, colors.pupils), (None, None));
        for _ in 0..8 {
            colors = after(colors, 3830).unwrap();
        }
        // White is no color, so nothing is kept.
        assert_eq!(colors, Colors::default());
        assert!(after(colors, 3830).unwrap_err().contains("clean"));
        assert_eq!(after(colors, 5464).unwrap().eyes, Some(0xefef_efff));
        assert_eq!(after(colors, 6766).unwrap().pupils, Some(0xdfdf_dfff));
        assert!(after(colors, 2).is_err());
    }

    #[test]
    fn only_tones_of_the_picker_count() {
        let sent = |n: &str| picked(&format!("action|setSkin\ncolor|{n}"));
        assert_eq!(sent("1348237567"), Some(0x505c_78ff));
        assert_eq!(sent(&0xb4ce_ffffu32.to_string()), Some(0xb4ce_ffff));
        assert_eq!(
            sent(&(0xb4ce_ffffu32 as i32).to_string()),
            Some(0xb4ce_ffff)
        );
        assert_eq!(
            (sent("1"), sent("red"), picked("action|setSkin")),
            (None, None, None)
        );
    }

    #[test]
    fn the_shelf_has_every_dye() {
        assert!(DYES.iter().zip(&SHELF).all(|(d, s)| d.0 == s.0));
        assert!(goods().all(|raw| !effects::usable(raw.into()) && !decor::is_tool(raw.into())));
    }
}
