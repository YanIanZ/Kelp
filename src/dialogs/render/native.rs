use super::super::component::*;
use super::super::response::DialogResponse;
use super::Renderer;
use crate::base::{ComfortError, ComfortResult};
use crate::text::rich::{escape_native as esc, Rgba, RichText, TextColor};
use std::collections::BTreeMap;
use std::fmt::Write;

/// Line-oriented dialog text for the native client. Emits only the commands
/// that the dialog studio, the store and the door question use.
///
/// Fallbacks: rows, columns and grids stack vertically. Tables, lists, items and
/// progress become text. Tabs become buttons. Tooltips follow their component.
/// Disabled buttons become text. Numbers use a text field.
///
/// Errors: images, choices, passwords and multiline text, because no
/// verified native command exists for them in Kelp yet.
pub struct NativeRenderer;

impl Renderer for NativeRenderer {
    fn render(&self, d: &Dialog, token: &str) -> ComfortResult<String> {
        let rgba = |c: Rgba| c.0.map(|v| v.to_string()).join(",");
        // The reset code is not a color, so it cannot be the default.
        let text = match d.theme.text {
            TextColor::Default => TextColor::White,
            color => color,
        };
        let mut out = format!("set_default_color|`{}\n", text.native_code());
        if d.theme != DialogTheme::CLIENT {
            let (background, border) = (rgba(d.theme.background), rgba(d.theme.border));
            let _ = write!(
                out,
                "set_bg_color|{background}|\nset_border_color|{border}|\n"
            );
        }
        if !matches!(d.body().first(), Some(Component::Standing { .. })) {
            let (title, icon) = (d.title().native(), d.icon.map_or(0, |i| i.get()));
            let _ = write!(
                out,
                "add_label_with_icon|big|{title}|left|{icon}|\nadd_spacer|small|\n"
            );
        }
        let mut close = "Close".to_owned();
        for c in d.body() {
            component(c, &mut out, &mut close)?;
        }
        let default = d.buttons().find(|b| b.default && b.enabled);
        let default = default.map_or(String::new(), |b| b.label.native());
        let _ = write!(out, "end_dialog|{}|{close}|{default}|", esc(token));
        Ok(out)
    }
}

fn unsupported(what: &str) -> ComfortError {
    ComfortError::validation(format!("native renderer does not support {what}"))
}

/// Everything about a dialog that a native client cannot show, or shows
/// differently from its definition. Hidden tabs are included. Messages starting
/// with `error` make [`NativeRenderer`] fail.
pub fn native_issues(d: &Dialog) -> Vec<String> {
    fn visit(c: &Component, out: &mut Vec<String>) {
        match c {
            Component::Tabs { tabs, .. } => tabs
                .iter()
                .flat_map(|t| &t.body)
                .for_each(|c| visit(c, out)),
            _ => c.children().iter().for_each(|c| visit(c, out)),
        }
        let note = match c {
            Component::Image { asset, .. } => format!("error: image '{asset}'"),
            Component::Input(i) => {
                let what = match &i.kind {
                    InputKind::Text { secret: true, .. } => "a password",
                    InputKind::Text { rules, .. } if rules.multiline => "multiline text",
                    InputKind::Choice { .. } | InputKind::Multi { .. } => "a choice",
                    InputKind::Number { slider: true, .. } => {
                        out.push(format!("note: slider '{}' becomes a text field", i.name));
                        return;
                    }
                    _ => return,
                };
                format!("error: input '{}' is {what}", i.name)
            }
            Component::Row(_) | Component::Grid { .. } => "note: columns are stacked".into(),
            Component::Table { .. } => "note: a table becomes lines of text".into(),
            Component::Tooltip { .. } => "note: a tooltip is always visible".into(),
            Component::Progress { .. } => "note: a progress bar becomes text".into(),
            Component::Text {
                align: crate::text::Align::Center | crate::text::Align::Right,
                ..
            } => "note: text is always aligned left".into(),
            _ => return,
        };
        out.push(note);
    }
    let mut out = Vec::new();
    d.body().iter().for_each(|c| visit(c, &mut out));
    out.sort();
    out.dedup();
    out
}

fn text(out: &mut String, t: &RichText) {
    let _ = writeln!(out, "add_textbox|{}|left|", t.native());
}

fn component(c: &Component, out: &mut String, close: &mut String) -> ComfortResult<()> {
    match c {
        Component::Header(t) => text(
            out,
            &RichText::default().colored(t.plain(), TextColor::Gold),
        ),
        Component::Subtitle(t) | Component::Text { text: t, .. } => text(out, t),
        Component::Notice { kind, text: t } => {
            let color = match kind {
                NoticeKind::Info => TextColor::White,
                NoticeKind::Success => TextColor::Green,
                NoticeKind::Warning => TextColor::Yellow,
                NoticeKind::Error => TextColor::Red,
            };
            text(out, &RichText::default().colored(t.plain(), color));
        }
        Component::Divider | Component::Spacer => out.push_str("add_spacer|small|\n"),
        Component::Image { .. } => return Err(unsupported("images")),
        Component::Item {
            item,
            count,
            caption,
        } => {
            let line = RichText::new(format!("{count} x ")).append(caption.clone());
            let _ = writeln!(
                out,
                "add_label_with_icon|small|{}|left|{}|",
                line.native(),
                item.get()
            );
        }
        Component::Standing {
            name,
            level,
            experience,
            needed,
        } => {
            let _ = writeln!(
                out,
                "add_player_info|{}|{level}|{experience}|{needed}|\nadd_spacer|small|",
                name.native()
            );
        }
        Component::Entry { item, text } => {
            let _ = writeln!(
                out,
                "add_label_with_icon|small|{}|left|{}|",
                text.native(),
                item.get()
            );
        }
        Component::Progress { label, value, max } => {
            text(out, &label.clone().text(format!(": {value} of {max}")))
        }
        Component::List(items) => items
            .iter()
            .for_each(|i| text(out, &RichText::new("- ").append(i.clone()))),
        Component::Table { headers, rows } => {
            for row in rows {
                let cells = headers
                    .iter()
                    .zip(row)
                    .map(|(h, c)| format!("{}: {}", h.plain(), c.plain()));
                text(out, &cells.collect::<Vec<_>>().join(", ").into());
            }
        }
        Component::Button(b) if b.kind == ButtonKind::Close => *close = b.label.native(),
        // At the end of the dialog.
        Component::Button(b) if b.default && b.enabled => {}
        Component::Button(b) if !b.enabled => text(out, &b.label.clone().text(" (unavailable)")),
        // The client makes the icon the button and shows the label beside it.
        Component::Button(Button {
            icon: Some(icon),
            label,
            action,
            ..
        }) => {
            let _ = writeln!(
                out,
                "add_label_with_icon_button|small|{}|left|{}|{action}|",
                label.native(),
                icon.get()
            );
        }
        Component::Button(b) => {
            // Custom buttons carry colors, but the client puts them side by side until they
            // cover each other and leave the dialog. These get a line of their own.
            let color = match b.tone {
                Tone::Primary => "`2",
                Tone::Danger => "`4",
                Tone::Plain | Tone::Unset => "",
            };
            if !color.is_empty() {
                let label = esc(&b.label.plain());
                let _ = writeln!(out, "add_button|{}|{color}{label}``|noflags|0|0|", b.action);
                return Ok(());
            }
            let _ = writeln!(
                out,
                "add_button|{}|{}|noflags|0|0|",
                b.action,
                b.label.native()
            );
        }
        Component::Input(i) => input(i, out)?,
        Component::Section { title, body } => {
            text(out, title);
            body.iter().try_for_each(|c| component(c, out, close))?;
        }
        // Pictures have a fixed share of the width, so the client breaks the lines.
        Component::Row(body) if pictures(body).is_some() => {
            out.push_str("set_custom_spacing|x:5;y:10|\n");
            for (action, path) in pictures(body).unwrap_or_default() {
                let _ = writeln!(
                    out,
                    "add_custom_button|{action}|image:{path};image_size:400,260;width:0.19;|"
                );
            }
            out.push_str("add_custom_break|\nadd_spacer|small|\nset_custom_spacing|x:0;y:0|\n");
        }
        Component::Row(body) | Component::Column(body) | Component::Grid { cells: body, .. } => {
            body.iter().try_for_each(|c| component(c, out, close))?
        }
        Component::Tabs { active, tabs } => {
            for t in tabs {
                let mark = if t.key == *active { "> " } else { "" };
                let _ = writeln!(
                    out,
                    "add_button|tab.{}|{mark}{}|noflags|0|0|",
                    t.key,
                    t.title.native()
                );
            }
            c.children()
                .iter()
                .try_for_each(|c| component(c, out, close))?;
        }
        Component::Tooltip { body, text: t } => {
            component(body, out, close)?;
            text(out, t);
        }
    }
    Ok(())
}

/// Actions and images of a row in which every button is a picture.
fn pictures(row: &[Component]) -> Option<Vec<(&str, &'static str)>> {
    let all: Option<Vec<_>> = row
        .iter()
        .map(|c| match c {
            Component::Button(b) if b.enabled => Some((b.action.as_str(), b.picture?)),
            _ => None,
        })
        .collect();
    all.filter(|all| !all.is_empty())
}

fn input(i: &Input, out: &mut String) -> ComfortResult<()> {
    let (value, max) = match &i.kind {
        InputKind::Text { secret: true, .. } => return Err(unsupported("password inputs")),
        InputKind::Text { rules, .. } if rules.multiline => {
            return Err(unsupported("multiline inputs"))
        }
        InputKind::Text { value, rules, .. } => (value.clone(), rules.max),
        InputKind::Number { value, .. } => (value.to_string(), 20),
        InputKind::Item { value, .. } => (value.to_string(), 0),
        InputKind::Toggle { value } => (if *value { "1" } else { "0" }.into(), 0),
        InputKind::Choice { .. } | InputKind::Multi { .. } => return Err(unsupported("choices")),
    };
    if i.read_only {
        text(out, &i.label.clone().text(format!(": {value}")));
        return Ok(());
    }
    if let Some(e) = &i.error {
        text(
            out,
            &RichText::default().colored(format!("{} {e}", i.label.plain()), TextColor::Red),
        );
    }
    if let InputKind::Item { prompt, .. } = &i.kind {
        let label = i.label.native();
        let _ = writeln!(out, "add_item_picker|{}|{label}|{}|", i.name, esc(prompt));
        return Ok(());
    }
    if matches!(i.kind, InputKind::Toggle { .. }) {
        // As Wureta sends it, which has no separator at the end.
        let _ = writeln!(out, "add_checkbox|{}|{}|{value}", i.name, i.label.native());
        return Ok(());
    }
    // A long line gets a box that wraps it, as the notebook of Wureta does.
    if max > 200 {
        let (label, value) = (i.label.native(), esc(&value));
        let _ = writeln!(
            out,
            "add_text_box_input|{}|{label}|{value}|{max}|7|",
            i.name
        );
        return Ok(());
    }
    let _ = writeln!(
        out,
        "add_text_input|{}|{}|{}|{max}|",
        i.name,
        i.label.native(),
        esc(&value)
    );
    Ok(())
}

/// Decodes a native `dialog_return` text packet. Duplicate keys are rejected
/// because the two readers of an ambiguous message could disagree.
pub fn parse_response(packet: &str) -> ComfortResult<DialogResponse> {
    let bad = |m: &str| ComfortError::validation(format!("dialog response: {m}"));
    if packet.len() > 16 * 1024 {
        return Err(ComfortError::limit_exceeded("dialog response too large"));
    }
    let mut fields = BTreeMap::new();
    for line in packet.lines() {
        let line = line.trim_end_matches('\0');
        let line = line.strip_prefix('|').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        let (key, value) = line
            .split_once('|')
            .ok_or_else(|| bad("missing separator"))?;
        if value.contains('|') || fields.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(bad("ambiguous field"));
        }
    }
    if fields.remove("action").as_deref() != Some("dialog_return") {
        return Err(bad("wrong action"));
    }
    Ok(DialogResponse {
        token: fields
            .remove("dialog_name")
            .ok_or_else(|| bad("missing name"))?,
        action: fields.remove("buttonClicked").filter(|a| !a.is_empty()),
        fields,
    })
}
