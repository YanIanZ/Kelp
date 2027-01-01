//! What a click on "info" in the bag shows: the words of the item file about an item, and how
//! seeds of it are made, in the order of the original.
use super::blocks::{self, Kind, Note};
use super::cards::{self, card};
use super::*;
use crate::dialogs::Dialog;
use crate::text::{RichText, TextColor};

/// A text with the color codes of clients. Codes that Kelp does not know are left out.
fn colored(text: &str) -> RichText {
    let mut all = RichText::default();
    // What follows two in a row, or stands at the beginning, has no color.
    let mut plain = true;
    for part in text.split('`') {
        let mut rest = part.chars();
        let color = rest.next().and_then(TextColor::from_native_code);
        all = match color.filter(|_| !plain) {
            Some(color) => all.colored(rest.as_str(), color),
            None => all.text(part),
        };
        plain = part.is_empty() && !plain;
    }
    all
}

/// Sentences before the description. They only promise what happens here.
fn facts(raw: u32, note: &Note, farm: &farm::Farm) -> Vec<RichText> {
    let white = |t: RichText, raw: u32| match blocks::name(raw) {
        Some(name) => t.colored(name, TextColor::White),
        None => t,
    };
    let kind = blocks::find(raw).map(|b| b.kind);
    let small = |text: &str| RichText::default().colored(text, TextColor::Aqua);
    let mut all = Vec::new();
    if kind == Some(Kind::Lock) {
        all.push(RichText::new(
            "A lock makes it so only you (and designated friends) can edit an area.",
        ));
    }
    let recipe = farm.recipes().find(|(seed, _)| *seed == raw + 1);
    match recipe {
        Some((seed, (one, other))) => {
            all.push(RichText::new("Rarity: ").colored(note.rarity.to_string(), TextColor::White));
            let t = white(RichText::new("To grow, plant a "), seed);
            let t = white(t.text(".   (Or splice a "), one);
            all.push(white(t.text(" with a "), other).text(")"));
        }
        None => all.push(RichText::new("This item can't be spliced.")),
    }
    if recipe.is_none() && !farm.leaves_seeds(raw) {
        all.push(small("This item never drops any seeds."));
    }
    let plain = matches!(
        kind,
        None | Some(Kind::Solid | Kind::Decor | Kind::Platform | Kind::Wall | Kind::Hurts)
    );
    if note.wrench && !plain {
        all.push(small(
            "This item has special properties you can adjust with the Wrench.",
        ));
    }
    if blocks::flips(raw) {
        all.push(small(
            "This item can be placed in two directions, depending on the direction you're facing.",
        ));
    }
    all
}

fn about(raw: u32, farm: &farm::Farm) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).ok_or_else(|| ComfortError::not_found("item"))?;
    let d = card("card.about", &format!("About {name}"), raw)?;
    let d = if farm.is_seed(raw) {
        let tree = blocks::name(raw - 1).unwrap_or_default();
        let rarity = blocks::note(raw - 1).map(|n| n.rarity);
        d.text(
            RichText::new("Plant this seed to grow a ")
                .colored(format!("{tree} Tree."), TextColor::SoftWhite),
        )
        .each(rarity, |d, n| {
            d.spacer()
                .text(RichText::new("Rarity: ").colored(n.to_string(), TextColor::SoftWhite))
        })
    } else {
        let nothing = Note::default();
        let note = blocks::note(raw).unwrap_or(&nothing);
        d.each(facts(raw, note, farm), |d, line| d.text(line))
            .when(!note.about.is_empty(), |d| {
                d.spacer().text(colored(&note.about))
            })
    };
    d.spacer().close_button("OK").build()
}

impl Connections {
    /// Answers a click on "info". None for other packets.
    pub(super) fn asks_about(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        text: &str,
    ) -> Option<Arc<[u8]>> {
        if dialogs::field(text, "action") != Some("info") {
            return None;
        }
        let raw = dialogs::field(text, "itemID").and_then(|n| n.trim().parse::<u32>().ok());
        let raw = raw.unwrap_or(0);
        // The questions of a trade are not covered up.
        if self.held(state, slot, raw) > 0 && self.deal_of(account).is_none() {
            self.show_card(slot, about(raw, &self.farm), cards::View::About);
        }
        Some(Arc::from([]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};
    use std::collections::BTreeMap;

    #[test]
    fn colors_of_the_item_file_survive_and_nothing_else_does() {
        let shown = |text: &str| colored(text).native();
        assert_eq!(shown("plain, really"), "plain, really");
        assert_eq!(shown("the `4Dragons`` win"), "the `4Dragons`` win");
        // Letters that are codes as well, at the beginning and after the end of a color.
        assert_eq!(shown("west `2a``west"), "west `2a``west");
        assert_eq!(shown("a|b\nend_dialog|x<CR>"), "a/b end_dialog/x(CR)");
    }

    #[test]
    fn an_item_says_how_it_is_made_and_what_it_leaves() {
        let kind = |parents, seedless| farm::Kind {
            seconds: 4,
            rarity: 9,
            parents,
            returns: false,
            seedless,
            farmable: false,
        };
        let farm = farm::Farm::new(BTreeMap::from([
            (3, kind(None, false)),
            (11, kind(None, true)),
            (101, kind(Some((3, 11)), false)),
        ]));
        let drawn = |raw| {
            let d = about(raw, &farm).unwrap();
            NativeRenderer.render(&d, "kd_1").unwrap()
        };
        let wood = drawn(100);
        let name = blocks::name(100).unwrap();
        for text in [
            format!("|big|`wAbout {name}``|left|100|"),
            format!("To grow, plant a `w{name} Seed``."),
            "(Or splice a `wDirt Seed`` with a `wRock Seed``)".into(),
            "end_dialog|kd_1|OK||".into(),
        ] {
            assert!(wood.contains(&text), "{text}: {wood}");
        }
        assert!(!wood.contains("never drops"));
        let (dirt, rock) = (drawn(2), drawn(10));
        assert!(dirt.contains("can't be spliced") && !dirt.contains("never drops"));
        assert!(rock.contains("never drops any seeds"));
        assert!(drawn(3).contains("Plant this seed to grow a `0Dirt Tree.``"));
        assert!(about(9999, &farm).is_err());
    }
}
