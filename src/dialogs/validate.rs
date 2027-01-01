//! Structural checks applied once, when a dialog is built.
use super::component::*;
use crate::base::{ComfortError, ComfortResult};
use std::collections::BTreeSet;

const MAX_COMPONENTS: usize = 256;
const MAX_DEPTH: usize = 6;
const MAX_TEXT: usize = 2048;
const MAX_RULES: usize = 32;

fn key(kind: &str, value: &str) -> ComfortResult<()> {
    let ok = (1..=80).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.:-".contains(&b));
    if ok {
        Ok(())
    } else {
        Err(ComfortError::validation(format!(
            "invalid {kind} '{value}'"
        )))
    }
}

pub(super) fn dialog(d: &Dialog) -> ComfortResult<()> {
    let fail = |why: String| Err(ComfortError::validation(format!("dialog {}: {why}", d.id)));
    if d.title.is_empty() {
        return fail("missing title".into());
    }
    if d.ttl_ms.is_some_and(|t| !(1000..=3_600_000).contains(&t)) {
        return fail("lifetime out of range".into());
    }
    if d.rules.len() > MAX_RULES {
        return fail("too many rules".into());
    }
    d.rules.iter().try_for_each(|r| r.validate(d))?;
    let mut names = BTreeSet::new();
    let mut actions = BTreeSet::new();
    let mut stack: Vec<(&Component, usize)> = d.body.iter().map(|c| (c, 1)).collect();
    let mut count = 0;
    while let Some((c, depth)) = stack.pop() {
        count += 1;
        if count > MAX_COMPONENTS || depth > MAX_DEPTH {
            return fail("too many or too deeply nested components".into());
        }
        // Hidden tabs are checked too, so a tab change cannot reveal a broken form.
        if let Component::Tabs { tabs, .. } = c {
            stack.extend(tabs.iter().flat_map(|t| &t.body).map(|c| (c, depth + 1)));
        } else {
            stack.extend(c.children().iter().map(|c| (c, depth + 1)));
        }
        match c {
            Component::Header(t)
            | Component::Subtitle(t)
            | Component::Text { text: t, .. }
            | Component::Notice { text: t, .. }
                if t.char_count() > MAX_TEXT =>
            {
                return fail("text too long".into());
            }
            Component::Progress { value, max, .. } if *max == 0 || value > max => {
                return fail("progress must be within 0..=max and max above zero".into());
            }
            Component::Table { headers, rows } => {
                if headers.is_empty() || rows.iter().any(|r| r.len() != headers.len()) {
                    return fail("table rows must match the headers".into());
                }
                if rows.len() * headers.len() > MAX_COMPONENTS {
                    return fail("table too large".into());
                }
            }
            Component::List(items) if items.len() > MAX_COMPONENTS => {
                return fail("list too large".into());
            }
            Component::Grid { columns, .. } if !(1..=8).contains(columns) => {
                return fail("grid must have 1 to 8 columns".into());
            }
            Component::Tabs { active, tabs } => {
                let mut keys = BTreeSet::new();
                for tab in tabs {
                    key("tab", &tab.key)?;
                    if !keys.insert(&tab.key) || !actions.insert(format!("tab.{}", tab.key)) {
                        return fail(format!("duplicate tab '{}'", tab.key));
                    }
                }
                if !keys.contains(active) {
                    return fail(format!("unknown active tab '{active}'"));
                }
            }
            Component::Button(b) => {
                key("action", &b.action)?;
                if !actions.insert(b.action.clone()) {
                    return fail(format!("duplicate action '{}'", b.action));
                }
            }
            Component::Input(i) => {
                key("input", &i.name)?;
                if matches!(i.name.as_str(), "action" | "dialog_name") {
                    return fail(format!("reserved input '{}'", i.name));
                }
                if !names.insert(&i.name) {
                    return fail(format!("duplicate input '{}'", i.name));
                }
                input(i)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn input(i: &Input) -> ComfortResult<()> {
    let ok = match &i.kind {
        InputKind::Text {
            value,
            rules,
            secret,
            ..
        } => {
            rules.min <= rules.max
                && usize::from(rules.max) <= MAX_TEXT
                && (value.is_empty() || (!secret && rules.check(value).is_ok()))
        }
        InputKind::Number {
            value,
            min,
            max,
            step,
            ..
        } => *step > 0 && min <= max && super::response::on_step(*value, *min, *max, *step),
        InputKind::Toggle { .. } => true,
        InputKind::Item { prompt, .. } => prompt.len() <= 128 && !prompt.contains(['|', '\n']),
        InputKind::Choice {
            options, selected, ..
        } => {
            let keys: BTreeSet<_> = options.iter().map(|o| &o.key).collect();
            !options.is_empty()
                && options.len() <= MAX_COMPONENTS
                && keys.len() == options.len()
                && options
                    .iter()
                    .all(|o| (1..=80).contains(&o.key.len()) && !o.key.contains(['|', '\n']))
                && selected.as_ref().is_none_or(|s| keys.contains(s))
        }
        // Keys travel as one comma-separated field.
        InputKind::Multi {
            options,
            selected,
            count: (min, max),
        } => {
            let keys: BTreeSet<_> = options.iter().map(|o| &o.key).collect();
            let available = options.iter().filter(|o| o.enabled).count();
            !options.is_empty()
                && options.len() <= MAX_COMPONENTS
                && keys.len() == options.len()
                && options
                    .iter()
                    .all(|o| (1..=80).contains(&o.key.len()) && !o.key.contains(['|', '\n', ',']))
                && min <= max
                && *max > 0
                && usize::from(*min) <= available
                && selected.len() <= usize::from(*max)
                && selected.iter().all(|s| keys.contains(s))
        }
    };
    if ok {
        Ok(())
    } else {
        Err(ComfortError::validation(format!(
            "input '{}' has invalid settings",
            i.name
        )))
    }
}
