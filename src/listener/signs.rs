//! Signs. What is written on one belongs to its tile, so it is stored with the world and gone
//! with the sign. Clients show it by themselves to whoever stands in front.
use super::cards::{card, View};
use super::*;
use crate::building;
use crate::dialogs::{Button, ButtonKind, Dialog, Input, Tone};
use crate::text::TextRules;

/// Bytes behind a tile that clients need to draw it, after the flag that announces them.
pub(crate) type Attachment = (u32, Vec<u8>);
/// Everything of this kind in a world that is being entered.
pub(crate) type Attachments = std::collections::BTreeMap<(u32, u32), Attachment>;
/// Flag of a tile with a sign or a door.
const WRITTEN: u32 = 0x0001_0000;
/// What an editor of clients takes, and Wureta allows.
pub(super) const RULES: TextRules = TextRules::line(0, 128);

/// A sign that somebody may write on.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sign {
    pub world: WorldId,
    pub place: (u32, u32),
    pub raw: u32,
}

pub(super) fn attachment(text: &str) -> Attachment {
    let length = u16::try_from(text.len()).unwrap_or(0);
    let text = &text.as_bytes()[..length.into()];
    let mut out = vec![2];
    out.extend(length.to_le_bytes());
    out.extend(text);
    out.extend(u32::MAX.to_le_bytes());
    (WRITTEN, out)
}

fn question(raw: u32, text: &str) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("Sign".into());
    card("card.sign", &format!("Edit {name}"), raw)?
        .field(Input::text("text", "What should it say?", RULES).with_text(text))
        .push_button(Button::new("write", "Write", ButtonKind::Submit).tone(Tone::Primary))
        .close_button("Cancel")
        .build()
}

impl Connections {
    pub(super) fn ask_to_write(&mut self, slot: usize, sign: Sign, text: &str) {
        let dialog = question(sign.raw, text);
        self.show_card(slot, dialog, View::Sign(sign));
    }

    /// Writes on a sign. All that was true when the question was opened is checked again.
    pub(super) async fn write(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        sign: Sign,
        text: &str,
    ) -> ComfortResult<()> {
        let away = || ComfortError::conflict("You are too far away.");
        let (player, world) = self.here(state, slot).ok_or_else(away)?;
        let (x, y) = sign.place;
        let body = state.players.get(&player).ok_or_else(away)?.body;
        if world != sign.world || !building::within_reach(body, x, y) {
            return Err(away());
        }
        self.hub.may_write(account, ledger::now_ms())?;
        let text = text.trim();
        let written = self
            .ledger
            .write_later(account, &world, (sign.place, sign.raw), text);
        let Some((cell, ticket)) = written.await? else {
            return Ok(());
        };
        self.unconfirmed.push(tools::Unconfirmed {
            ticket,
            account,
            change: tools::Change::Tile {
                world,
                place: sign.place,
                frame: tools::tile_frame(x, y, cell, Some(&attachment(text))),
                experience: 0,
                seen: Vec::new(),
            },
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_get_the_length_the_text_and_an_end() {
        let (flag, bytes) = attachment("Hé");
        assert_eq!((flag, &bytes[..3]), (0x1_0000, &[2, 3, 0][..]));
        assert_eq!(bytes[3..], *b"H\xc3\xa9\xff\xff\xff\xff");
        let long = "x".repeat(128);
        let frame = tools::tile_frame(1, 2, TileCell::AIR, Some(&attachment(&long)));
        assert_eq!(frame.len(), 68 + 1 + 2 + 128 + 4);
        assert_eq!(tools::tile_frame(1, 2, TileCell::AIR, None).len(), 117);
        assert!(question(20, "a|b").is_ok());
    }
}
