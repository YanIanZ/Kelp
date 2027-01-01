use super::super::component::*;
use super::Renderer;
use crate::base::ComfortResult;
use crate::text::wrap;

/// Headless plain-text renderer with full component support.
pub struct TextRenderer;

const WIDTH: usize = 60;

impl Renderer for TextRenderer {
    fn render(&self, dialog: &Dialog, _token: &str) -> ComfortResult<String> {
        let mut out = vec![format!("== {} ==", dialog.title().plain())];
        for c in dialog.body() {
            component(c, 0, &mut out);
        }
        Ok(out.join("\n") + "\n")
    }
}

fn component(c: &Component, depth: usize, out: &mut Vec<String>) {
    let pad = "  ".repeat(depth);
    let mut line = |s: String| out.push(format!("{pad}{s}").trim_end().to_owned());
    match c {
        Component::Header(t) => line(format!("# {}", t.plain())),
        Component::Subtitle(t) => line(format!("## {}", t.plain())),
        Component::Text { text, .. } => wrap(&text.plain(), WIDTH).into_iter().for_each(line),
        Component::Notice { kind, text } => line(format!("({kind:?}) {}", text.plain())),
        Component::Divider => line("-".repeat(WIDTH - 2 * depth)),
        Component::Spacer => line(String::new()),
        Component::Image { asset, alt } => line(format!("<image {asset}: {alt}>")),
        Component::Item {
            item,
            count,
            caption,
        } => line(format!("<{item}> x{count} {}", caption.plain())),
        Component::Standing {
            name,
            level,
            experience,
            needed,
        } => line(format!(
            "{} (level {level}, {experience}/{needed})",
            name.plain()
        )),
        Component::Entry { item, text } => line(format!("<{item}> {}", text.plain())),
        Component::Progress { label, value, max } => {
            let filled = (u128::from(*value) * 20 / u128::from(*max)) as usize;
            let bar = format!("{}{}", "#".repeat(filled), ".".repeat(20 - filled));
            line(format!("{} [{bar}] {value}/{max}", label.plain()));
        }
        Component::List(items) => items.iter().for_each(|i| line(format!("* {}", i.plain()))),
        Component::Table { headers, rows } => {
            let rows: Vec<Vec<String>> = std::iter::once(headers)
                .chain(rows)
                .map(|r| r.iter().map(|c| c.plain()).collect())
                .collect();
            let width = |i: usize| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
            let widths: Vec<_> = (0..headers.len()).map(width).collect();
            for r in rows {
                let cells = r.iter().zip(&widths).map(|(c, w)| format!("{c:<w$}"));
                line(cells.collect::<Vec<_>>().join(" | "));
            }
        }
        Component::Input(i) => {
            line(input(i));
            if let Some(e) = &i.error {
                line(format!("  ! {e}"));
            }
        }
        Component::Button(b) => line(button(b)),
        Component::Section { title, body } => {
            line(format!("[{}]", title.plain()));
            body.iter().for_each(|c| component(c, depth + 1, out));
        }
        Component::Row(body) => {
            let mut cells = Vec::new();
            body.iter().for_each(|c| component(c, 0, &mut cells));
            line(cells.join("  "));
        }
        Component::Column(body) => body.iter().for_each(|c| component(c, depth, out)),
        Component::Grid { columns, cells } => {
            for row in cells.chunks(usize::from(*columns)) {
                let mut parts = Vec::new();
                row.iter().for_each(|c| component(c, 0, &mut parts));
                out.push(format!("{pad}{}", parts.join("  ")));
            }
        }
        Component::Tabs { active, tabs } => {
            let names = tabs.iter().map(|t| {
                let title = t.title.plain();
                if t.key == *active {
                    format!("*{title}*")
                } else {
                    title
                }
            });
            line(format!("<{}>", names.collect::<Vec<_>>().join(" | ")));
            c.children()
                .iter()
                .for_each(|c| component(c, depth + 1, out));
        }
        Component::Tooltip { body, text } => {
            component(body, depth, out);
            out.push(format!("{pad}  (? {})", text.plain()));
        }
    }
}

fn button(b: &Button) -> String {
    let label = b.label.plain();
    match (b.enabled, &b.kind) {
        (false, _) => format!("[{label}] (disabled)"),
        (_, ButtonKind::Confirm) => format!("[!{label}]"),
        (_, ButtonKind::Navigate(to)) => format!("[{label} -> {to}]"),
        _ => format!("[{label}]"),
    }
}

fn input(i: &Input) -> String {
    let label = i.label.plain();
    let lock = if i.read_only { " (read-only)" } else { "" };
    match &i.kind {
        InputKind::Text { secret: true, .. } => format!("{label}: ********{lock}"),
        InputKind::Text { value, .. } => {
            format!("{label}: \"{}\"{lock}", value.replace('\n', "\\n"))
        }
        InputKind::Number {
            value, min, max, ..
        } => format!("{label}: {value} ({min}..{max}){lock}"),
        InputKind::Item { value, .. } => format!("{label}: item {value}{lock}"),
        InputKind::Toggle { value } => {
            format!("[{}] {label}{lock}", if *value { 'x' } else { ' ' })
        }
        InputKind::Choice {
            options, selected, ..
        } => {
            let options = options.iter().map(|o| {
                let mark = if selected.as_ref() == Some(&o.key) {
                    "(x)"
                } else {
                    "( )"
                };
                format!(
                    "{mark} {}{}",
                    o.label.plain(),
                    if o.enabled { "" } else { " (disabled)" }
                )
            });
            format!("{label}: {}{lock}", options.collect::<Vec<_>>().join("  "))
        }
        InputKind::Multi {
            options,
            selected,
            count: (min, max),
        } => {
            let options = options.iter().map(|o| {
                let mark = if selected.contains(&o.key) { 'x' } else { ' ' };
                let off = if o.enabled { "" } else { " (disabled)" };
                format!("[{mark}] {}{off}", o.label.plain())
            });
            let options = options.collect::<Vec<_>>().join("  ");
            format!("{label} (choose {min} to {max}): {options}{lock}")
        }
    }
}
