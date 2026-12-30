use super::super::component::*;
use super::Renderer;
use crate::base::ComfortResult;
use crate::text::rich::{escape_html as esc, Rgba};
use crate::text::Align;
use std::fmt::Write;

/// Standalone page for local preview. It has no script and submits nothing.
/// Images show their alternative text because assets live outside Kelp.
pub struct HtmlRenderer;

const CSS: &str = "body{background:#0b1720;color:#eef6f6;font:15px/1.5 system-ui,sans-serif;display:grid;place-items:center;min-height:100vh;margin:0}\
main{width:min(34rem,92vw);padding:1.25rem;border:2px solid;border-radius:8px;display:grid;gap:.6rem}\
h1,h2,h3,p,ul{margin:0}h1{font-size:1.3rem}h2{font-size:1.1rem}h3{font-size:1rem;font-weight:500}hr{width:100%;opacity:.4}\
.row{display:flex;gap:.6rem;align-items:center;flex-wrap:wrap}.col,.grid,section{display:grid;gap:.5rem}section{padding-left:.75rem}\
label{display:grid;gap:.2rem}input,select,textarea,button{font:inherit;padding:.35rem .6rem}\
.error{color:#ff9d9d}.warning{color:#f5e663}.success{color:#7fe39a}td,th{text-align:left;padding:.15rem .75rem .15rem 0}";

fn color(c: Rgba) -> String {
    let [r, g, b, a] = c.0;
    format!("rgb({r} {g} {b} / {:.3})", f32::from(a) / 255.0)
}

impl Renderer for HtmlRenderer {
    fn render(&self, d: &Dialog, _token: &str) -> ComfortResult<String> {
        let title = d.title();
        let mut out = format!(
            "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>{}</title><style>{CSS}</style>\
             <main style=\"background:{};border-color:{};color:{}\"><h1>{}</h1>",
            esc(&title.plain()),
            color(d.theme.background),
            color(d.theme.border),
            d.theme.text.css(),
            title.html()
        );
        d.body().iter().for_each(|c| component(c, &mut out));
        out.push_str("</main></html>\n");
        Ok(out)
    }
}

fn wrap(out: &mut String, open: &str, close: &str, body: &[Component]) {
    out.push_str(open);
    body.iter().for_each(|c| component(c, out));
    out.push_str(close);
}

fn component(c: &Component, out: &mut String) {
    // Writing to a String cannot fail.
    let _ = match c {
        Component::Header(t) => write!(out, "<h2>{}</h2>", t.html()),
        Component::Subtitle(t) => write!(out, "<h3>{}</h3>", t.html()),
        Component::Text { text, align } => {
            let align = match align {
                Align::Left => "left",
                Align::Center => "center",
                Align::Right => "right",
            };
            write!(out, "<p style=\"text-align:{align};white-space:pre-line\">{}</p>", text.html())
        }
        Component::Notice { kind, text } => {
            let class = format!("{kind:?}").to_lowercase();
            write!(out, "<p class=\"{class}\" role=\"status\">{}</p>", text.html())
        }
        Component::Divider => write!(out, "<hr>"),
        Component::Spacer => write!(out, "<div style=\"height:.5rem\"></div>"),
        Component::Image { asset, alt } => {
            write!(out, "<p>Image {}: {}</p>", esc(asset), esc(alt))
        }
        Component::Item { item, count, caption } => {
            write!(out, "<p>{item} &times; {count} {}</p>", caption.html())
        }
        Component::Standing { name, level, experience, needed } => write!(out, "<h2>{} <small>level {level}, {experience}/{needed}</small></h2>", name.html()),
        Component::Entry { item, text } => write!(out, "<p>{item} {}</p>", text.html()),
        Component::Progress { label, value, max } => write!(
            out,
            "<label>{} ({value}/{max})<progress value=\"{value}\" max=\"{max}\"></progress></label>",
            label.html()
        ),
        Component::List(items) => {
            let items: String = items.iter().map(|i| format!("<li>{}</li>", i.html())).collect();
            write!(out, "<ul>{items}</ul>")
        }
        Component::Table { headers, rows } => {
            let cells = |row: &[crate::text::RichText], tag: &str| -> String {
                row.iter().map(|c| format!("<{tag}>{}</{tag}>", c.html())).collect()
            };
            let body: String = rows.iter().map(|r| format!("<tr>{}</tr>", cells(r, "td"))).collect();
            write!(out, "<table><tr>{}</tr>{body}</table>", cells(headers, "th"))
        }
        Component::Input(i) => return input(i, out),
        Component::Button(b) => write!(
            out,
            "<button type=\"button\"{}>{}</button>",
            if b.enabled { "" } else { " disabled" },
            b.label.html()
        ),
        Component::Section { title, body } => {
            return wrap(out, &format!("<section><h3>{}</h3>", title.html()), "</section>", body)
        }
        Component::Row(body) => return wrap(out, "<div class=\"row\">", "</div>", body),
        Component::Column(body) => return wrap(out, "<div class=\"col\">", "</div>", body),
        Component::Grid { columns, cells } => {
            let open = format!("<div class=\"grid\" style=\"grid-template-columns:repeat({columns},1fr)\">");
            return wrap(out, &open, "</div>", cells);
        }
        Component::Tabs { active, tabs } => {
            let buttons: String = tabs
                .iter()
                .map(|t| {
                    let on = t.key == *active;
                    format!("<button type=\"button\" aria-pressed=\"{on}\">{}</button>", t.title.html())
                })
                .collect();
            return wrap(out, &format!("<div class=\"row\">{buttons}</div>"), "", c.children());
        }
        Component::Tooltip { body, text } => {
            let open = format!("<div title=\"{}\">", esc(&text.plain()));
            return wrap(out, &open, "</div>", std::slice::from_ref(body));
        }
    };
}

fn input(i: &Input, out: &mut String) {
    let off = if i.read_only { " disabled" } else { "" };
    let control = match &i.kind {
        InputKind::Text { secret: true, .. } => format!("<input type=\"password\"{off}>"),
        InputKind::Text { value, rules, .. } if rules.multiline => {
            format!("<textarea maxlength=\"{}\"{off}>{}</textarea>", rules.max, esc(value))
        }
        InputKind::Text { value, rules, search, .. } => format!(
            "<input type=\"{}\" maxlength=\"{}\" value=\"{}\"{off}>",
            if *search { "search" } else { "text" },
            rules.max,
            esc(value)
        ),
        InputKind::Number { value, min, max, step, slider } => format!(
            "<input type=\"{}\" min=\"{min}\" max=\"{max}\" step=\"{step}\" value=\"{value}\"{off}>",
            if *slider { "range" } else { "number" }
        ),
        InputKind::Item { value, .. } => {
            format!("<input type=\"number\" min=\"0\" value=\"{value}\"{off}>")
        }
        InputKind::Toggle { value } => {
            format!("<input type=\"checkbox\"{}{off}>", if *value { " checked" } else { "" })
        }
        InputKind::Choice { options, selected, .. } => {
            let options: String = options
                .iter()
                .map(|o| {
                    format!(
                        "<option{}{}>{}</option>",
                        if selected.as_ref() == Some(&o.key) { " selected" } else { "" },
                        if o.enabled { "" } else { " disabled" },
                        esc(&o.label.plain())
                    )
                })
                .collect();
            format!("<select{off}>{options}</select>")
        }
        InputKind::Multi { options, selected, .. } => options
            .iter()
            .map(|o| {
                format!(
                    "<span><input type=\"checkbox\"{}{}> {}</span>",
                    if selected.contains(&o.key) { " checked" } else { "" },
                    if o.enabled && !i.read_only { "" } else { " disabled" },
                    esc(&o.label.plain())
                )
            })
            .collect(),
    };
    let error = i
        .error
        .as_ref()
        .map(|e| format!("<span class=\"error\">{}</span>", esc(e)));
    let _ = write!(
        out,
        "<label>{}{control}{}</label>",
        i.label.html(),
        error.unwrap_or_default()
    );
}
