//! Personal dialog styles. Client fields are data, never dialog markup.
use super::*;
use crate::logon;

/// The look of every other dialog, see `DialogTheme::KELP`.
const DEFAULT: &str = "Kelp Cove|Welcome to my world!|123A2AF0|4FA86CFF|w|w";
pub(super) const FIELDS: [(&str, &str, usize); 6] = [
    ("title", "Panel title", 28),
    ("body", "Message", 96),
    ("bg", "Background RGBA", 8),
    ("edge", "Border RGBA", 8),
    ("textcolor", "Text code", 1),
    ("accent", "Title code", 1),
];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Style(pub(super) [String; 6]);

impl Default for Style {
    fn default() -> Self {
        Self::decode(DEFAULT).unwrap()
    }
}

fn rgba(hex: &str) -> Option<String> {
    if hex.len() != 8 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    let [r, g, b, a] = n.to_be_bytes();
    Some(format!("{r},{g},{b},{a}"))
}

impl Style {
    pub fn decode(raw: &str) -> Option<Self> {
        if raw.len() > 512 {
            return None;
        }
        let fields: [String; 6] = raw
            .split('|')
            .map(str::to_owned)
            .collect::<Vec<_>>()
            .try_into()
            .ok()?;
        for (v, (_, _, limit)) in fields.iter().zip(FIELDS) {
            if v.trim().is_empty()
                || v.len() > limit
                || !v
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" .,!?:-_()'".contains(&b))
            {
                return None;
            }
        }
        rgba(&fields[2])?;
        rgba(&fields[3])?;
        if !fields[4..]
            .iter()
            .all(|v| "w0123456789op".contains(v.as_str()))
        {
            return None;
        }
        Some(Self(fields))
    }

    fn start(&self, title: &str, icon: u16) -> String {
        let [_, _, bg, edge, text, accent] = &self.0;
        format!("set_default_color|\x60{text}\nset_bg_color|{}|\nset_border_color|{}|\nadd_label_with_icon|big|\x60{accent}{title}\x60\x60|left|{icon}|\nadd_spacer|small|\n",rgba(bg).unwrap(),rgba(edge).unwrap())
    }
    pub fn panel(&self, title: &str, body: &str, icon: u16) -> Arc<[u8]> {
        logon::dialog(&format!(
            "{}add_textbox|{body}|left|\nend_dialog|kelp_panel|Close||",
            self.start(title, icon)
        ))
        .into()
    }
}

/// A style on its way to the store, with the form it was submitted in.
pub(super) struct Unsaved {
    pub style: Style,
    pub form: studio::Form,
}

#[derive(Default)]
pub(super) struct Editor {
    pub style: Style,
    /// Accepted, but not handed to the store yet.
    pub(super) unsaved: Option<Unsaved>,
    pub(super) studio: studio::Studio,
}

pub(super) fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut values = text
        .lines()
        .filter_map(|l| l.strip_prefix('|').unwrap_or(l).split_once('|'))
        .filter(|(k, _)| *k == key);
    let (_, value) = values.next()?;
    (values.next().is_none() && !value.contains('|')).then_some(value)
}

pub(super) fn command(text: &str) -> Option<&str> {
    if field(text, "action") == Some("input") {
        field(text, "text")
    } else {
        None
    }
}

impl Editor {
    /// The answer to a style that was handed to the store.
    pub fn saved(&mut self, unsaved: Unsaved, stored: bool, now: u64) -> Arc<[u8]> {
        if stored {
            self.style = unsaved.style;
        }
        // The form is gone if the player has left the world in between.
        self.studio
            .saved(&unsaved.form, stored, now)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_markup_duplicates_and_bad_colors() {
        for v in ["a|b", "bad\nend_dialog", "\x60wspoof", "<CR>", "  "] {
            assert!(Style::decode(&DEFAULT.replace("Kelp Cove", v)).is_none());
        }
        assert!(Style::decode(&DEFAULT.replace("123A2AF0", "112233XY")).is_none());
        assert!(field("bg|A\n|bg|B", "bg").is_none());
        assert_eq!(rgba("112233FF").unwrap(), "17,34,51,255");
    }
}
