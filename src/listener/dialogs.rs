//! Personal dialog styles. Client fields are data, never dialog markup.
use super::*;
use crate::logon;
use std::fmt::Write;

const DEFAULT: &str = "Kelp Cove|Welcome to my world!|10354AEB|54E7CBFF|w|2";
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
    pub(super) fn edit(&self, name: &str, error: &str) -> Arc<[u8]> {
        // Keep the editor legible even when preview colors have no contrast.
        let mut ui = Self::default().start("Dialog studio", 32);
        if !error.is_empty() {
            writeln!(ui, "add_textbox|{error}|left|").unwrap()
        }
        ui.push_str("add_textbox|Use RRGGBBAA hex. Text codes: w white, 2 green, 4 red, 6 gold, 9 yellow.|left|\n");
        for ((key, label, max), value) in FIELDS.iter().zip(&self.0) {
            writeln!(ui, "add_text_input|{key}|{label}|{value}|{max}|").unwrap();
        }
        write!(ui,"add_button|preview|Preview|0|0|\nadd_button|reset|Preview defaults|0|0|\nend_dialog|{name}|Cancel||").unwrap();
        logon::dialog(&ui).into()
    }
    pub(super) fn preview(&self, name: &str) -> Arc<[u8]> {
        let mut ui = self.start(&self.0[0], 32);
        write!(ui,"add_textbox|{}|left|\nadd_spacer|small|\nadd_button|save|Save style|0|0|\nadd_button|edit|Keep editing|0|0|\nend_dialog|{name}|Cancel||",self.0[1]).unwrap();
        logon::dialog(&ui).into()
    }
}

/// A style on its way to the store, with the toolkit's form if that was used.
pub(super) struct Unsaved {
    pub style: Style,
    pub form: Option<studio::Form>,
}

#[derive(Default)]
pub(super) struct Editor {
    pub style: Style,
    pending: Option<(String, u64, Style, bool)>,
    next_save: u64,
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
    fn show(
        &mut self,
        style: Style,
        preview: bool,
        deadline: u64,
        error: &str,
    ) -> ComfortResult<Arc<[u8]>> {
        let name = format!("kd_{:016x}", accounts::random_id()?.get());
        let reply = if preview {
            style.preview(&name)
        } else {
            style.edit(&name, error)
        };
        self.pending = Some((name, deadline, style, preview));
        Ok(reply)
    }

    /// The answer to a style that was handed to the store.
    pub fn saved(&mut self, unsaved: Unsaved, stored: bool, now: u64) -> Arc<[u8]> {
        if stored {
            self.style = unsaved.style;
        }
        match unsaved.form {
            // The form is gone if the player has left the world in between.
            Some(form) => self.studio.saved(&form, stored, now).unwrap_or_default(),
            None if stored => logon::console("Style saved. Type /panel to view it.").into(),
            None => logon::console("Style could not be saved.").into(),
        }
    }

    pub fn handle(&mut self, text: &str, tick: u64, hz: u64) -> ComfortResult<Option<Arc<[u8]>>> {
        let until = tick.saturating_add(120 * hz);
        match field(text, "action") {
            Some("input") => match field(text, "text") {
                Some("/dialogs") => {
                    return self.show(self.style.clone(), false, until, "").map(Some)
                }
                Some("/panel") => {
                    return Ok(Some(self.style.panel(
                        &self.style.0[0],
                        &self.style.0[1],
                        32,
                    )))
                }
                _ => return Ok(None),
            },
            Some("dialog_return") => {}
            _ => return Ok(None),
        }
        let Some(name) = field(text, "dialog_name") else {
            return Ok(None);
        };
        if !self.pending.as_ref().is_some_and(|p| p.0 == name) {
            return Ok(None);
        }
        let (_, expiry, draft, preview) = self.pending.take().unwrap();
        if tick >= expiry {
            return Ok(Some(
                logon::console("Editor expired. Type /dialogs.").into(),
            ));
        }
        let reply = match (preview, field(text, "buttonClicked")) {
            (false, Some("reset")) => self.show(Style::default(), true, until, "")?,
            (false, Some("preview")) => {
                let values = FIELDS
                    .iter()
                    .map(|(key, _, _)| field(text, key))
                    .collect::<Option<Vec<_>>>();
                match values.and_then(|v| Style::decode(&v.join("|"))) {
                    Some(style) => self.show(style, true, until, "")?,
                    None => self.show(
                        draft,
                        false,
                        until,
                        "Check colors and use plain text without markup.",
                    )?,
                }
            }
            (true, Some("edit")) => self.show(draft, false, until, "")?,
            (true, Some("save")) => {
                if tick < self.next_save {
                    return Ok(Some(
                        logon::console("Please wait before saving another style.").into(),
                    ));
                }
                self.next_save = tick.saturating_add(3 * hz);
                self.unsaved = Some(Unsaved {
                    style: draft,
                    form: None,
                });
                Arc::from([])
            }
            _ => Arc::from([]),
        };
        Ok(Some(reply))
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
        assert!(Style::decode(&DEFAULT.replace("10354AEB", "112233XY")).is_none());
        assert!(field("bg|A\n|bg|B", "bg").is_none());
        assert_eq!(rgba("112233FF").unwrap(), "17,34,51,255");
    }
}
