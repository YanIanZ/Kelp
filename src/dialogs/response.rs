use super::component::*;
use crate::base::{ComfortError, ComfortResult};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

/// Untrusted answer as decoded by a transport adapter.
#[derive(Clone, Default, PartialEq)]
pub struct DialogResponse {
    pub token: String,
    /// `None` when the player dismissed the dialog.
    pub action: Option<String>,
    pub fields: BTreeMap<String, String>,
}

impl fmt::Debug for DialogResponse {
    // Fields may contain passwords.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DialogResponse")
            .field("action", &self.action)
            .field("fields", &self.fields.keys())
            .finish_non_exhaustive()
    }
}

/// Input value that satisfied its definition.
#[derive(Clone, PartialEq)]
pub enum Value {
    Text(String),
    Secret(String),
    Number(i64),
    Toggle(bool),
    Choice(Option<String>),
    Multi(BTreeSet<String>),
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(v) => write!(f, "{v:?}"),
            Self::Secret(_) => f.write_str("[redacted]"),
            Self::Number(v) => write!(f, "{v}"),
            Self::Toggle(v) => write!(f, "{v}"),
            Self::Choice(v) => write!(f, "{v:?}"),
            Self::Multi(v) => write!(f, "{v:?}"),
        }
    }
}

/// Messages by input name.
pub type FieldErrors = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values(pub(super) BTreeMap<String, Value>);

impl Values {
    fn missing(name: &str) -> ComfortError {
        ComfortError::internal(format!("dialog has no such input '{name}'"))
    }
    /// Text and password inputs.
    pub fn text(&self, name: &str) -> ComfortResult<&str> {
        match self.0.get(name) {
            Some(Value::Text(v) | Value::Secret(v)) => Ok(v),
            _ => Err(Self::missing(name)),
        }
    }
    pub fn number(&self, name: &str) -> ComfortResult<i64> {
        match self.0.get(name) {
            Some(Value::Number(v)) => Ok(*v),
            _ => Err(Self::missing(name)),
        }
    }
    pub fn toggle(&self, name: &str) -> ComfortResult<bool> {
        match self.0.get(name) {
            Some(Value::Toggle(v)) => Ok(*v),
            _ => Err(Self::missing(name)),
        }
    }
    pub fn choice(&self, name: &str) -> ComfortResult<Option<&str>> {
        match self.0.get(name) {
            Some(Value::Choice(v)) => Ok(v.as_deref()),
            _ => Err(Self::missing(name)),
        }
    }
    /// Keys selected in a multiple choice, in alphabetical order.
    pub fn choices(&self, name: &str) -> ComfortResult<&BTreeSet<String>> {
        match self.0.get(name) {
            Some(Value::Multi(v)) => Ok(v),
            _ => Err(Self::missing(name)),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub(super) fn on_step(value: i64, min: i64, max: i64, step: u32) -> bool {
    (min..=max).contains(&value)
        && (i128::from(value) - i128::from(min)) % i128::from(step.max(1)) == 0
}

/// Checks every field against the dialog that was actually shown.
pub(super) fn validate(
    dialog: &Dialog,
    fields: &BTreeMap<String, String>,
) -> Result<Values, FieldErrors> {
    let mut values = BTreeMap::new();
    let mut errors = FieldErrors::new();
    for input in dialog.inputs() {
        match field(input, fields.get(&input.name)) {
            Ok(value) => {
                values.insert(input.name.clone(), value);
            }
            Err(message) => {
                errors.insert(input.name.clone(), message);
            }
        }
    }
    for name in fields.keys().filter(|n| !values.contains_key(*n)) {
        errors
            .entry(name.clone())
            .or_insert_with(|| "unexpected field".into());
    }
    // Rules compare values, so they only make sense once each value is valid.
    if errors.is_empty() {
        for rule in &dialog.rules {
            if let Some((name, message)) = rule.check(&values) {
                errors.entry(name).or_insert(message);
            }
        }
    }
    if errors.is_empty() {
        Ok(Values(values))
    } else {
        Err(errors)
    }
}

fn field(input: &Input, raw: Option<&String>) -> Result<Value, String> {
    let raw = raw.filter(|_| !input.read_only);
    Ok(match &input.kind {
        InputKind::Text {
            value,
            rules,
            secret,
            ..
        } => {
            let text = match raw {
                Some(raw) => {
                    rules.check(raw).map_err(|e| e.message().to_owned())?;
                    raw.clone()
                }
                None if input.read_only => value.clone(),
                None => return Err("is missing".into()),
            };
            if *secret {
                Value::Secret(text)
            } else {
                Value::Text(text)
            }
        }
        InputKind::Number {
            value,
            min,
            max,
            step,
            ..
        } => Value::Number(match raw {
            Some(raw) => raw
                .trim()
                .parse()
                .ok()
                .filter(|n| on_step(*n, *min, *max, *step))
                .ok_or_else(|| format!("must be a number from {min} to {max}"))?,
            None if input.read_only => *value,
            None => return Err("is missing".into()),
        }),
        InputKind::Toggle { value } => Value::Toggle(match raw.map(String::as_str) {
            Some("1") => true,
            Some("0") => false,
            Some(_) => return Err("must be on or off".into()),
            None if input.read_only => *value,
            None => return Err("is missing".into()),
        }),
        InputKind::Item { value, .. } => Value::Number(match raw {
            Some(raw) => raw
                .trim()
                .parse::<u32>()
                .map_err(|_| "must be an item".to_owned())?
                .into(),
            None => (*value).into(),
        }),
        InputKind::Choice {
            options, selected, ..
        } => Value::Choice(match raw {
            Some(raw) if options.iter().any(|o| o.enabled && o.key == *raw) => Some(raw.clone()),
            Some(_) => return Err("is not an available choice".into()),
            None if input.read_only => selected.clone(),
            None => return Err("is missing".into()),
        }),
        InputKind::Multi {
            options,
            selected,
            count: (min, max),
        } => Value::Multi(match raw {
            Some(raw) => {
                let mut chosen = BTreeSet::new();
                for key in raw.split(',').filter(|k| !k.is_empty()) {
                    let offered = options.iter().any(|o| o.enabled && o.key == key);
                    if !offered || !chosen.insert(key.to_owned()) {
                        return Err("is not an available choice".into());
                    }
                }
                if !(usize::from(*min)..=usize::from(*max)).contains(&chosen.len()) {
                    return Err(format!("choose {min} to {max}"));
                }
                chosen
            }
            None if input.read_only => selected.clone(),
            None => return Err("is missing".into()),
        }),
    })
}

/// Clients press no button when somebody chooses an item. This takes it as the button that
/// submits, with what was shown in every field that they left out.
pub fn complete_pick(dialog: &Dialog, response: &mut DialogResponse) {
    let picked = |i: &Input| {
        matches!(i.kind, InputKind::Item { .. }) && response.fields.contains_key(&i.name)
    };
    if response.action.is_some() || !dialog.inputs().any(picked) {
        return;
    }
    let mut buttons = dialog.buttons();
    let submits = buttons.find(|b| b.enabled && b.kind == ButtonKind::Submit);
    response.action = submits.map(|b| b.action.clone());
    for input in dialog.inputs() {
        let shown = match &input.kind {
            InputKind::Text {
                value,
                secret: false,
                ..
            } => value.clone(),
            InputKind::Number { value, .. } => value.to_string(),
            InputKind::Toggle { value } => u8::from(*value).to_string(),
            _ => continue,
        };
        response.fields.entry(input.name.clone()).or_insert(shown);
    }
}

/// Copies valid answers and error messages into a dialog that is shown again.
/// Secrets are never echoed.
pub(super) fn annotate(
    dialog: &mut Dialog,
    fields: &BTreeMap<String, String>,
    errors: &FieldErrors,
) {
    fn visit(body: &mut [Component], fields: &BTreeMap<String, String>, errors: &FieldErrors) {
        for c in body {
            match c {
                Component::Input(input) => {
                    input.error = errors.get(&input.name).cloned();
                    if input.error.is_some() || input.read_only {
                        continue;
                    }
                    let Ok(value) = field(input, fields.get(&input.name)) else {
                        continue;
                    };
                    match (&mut input.kind, value) {
                        (InputKind::Text { value, .. }, Value::Text(v)) => *value = v,
                        (InputKind::Number { value, .. }, Value::Number(v)) => *value = v,
                        (InputKind::Toggle { value }, Value::Toggle(v)) => *value = v,
                        (InputKind::Item { value, .. }, Value::Number(v)) => {
                            *value = v.try_into().unwrap_or(*value);
                        }
                        (InputKind::Choice { selected, .. }, Value::Choice(v)) => *selected = v,
                        (InputKind::Multi { selected, .. }, Value::Multi(v)) => *selected = v,
                        _ => {}
                    }
                }
                Component::Section { body, .. }
                | Component::Row(body)
                | Component::Column(body)
                | Component::Grid { cells: body, .. } => visit(body, fields, errors),
                Component::Tooltip { body, .. } => {
                    visit(std::slice::from_mut(body), fields, errors)
                }
                Component::Tabs { tabs, .. } => {
                    for tab in tabs {
                        visit(&mut tab.body, fields, errors);
                    }
                }
                _ => {}
            }
        }
    }
    visit(&mut dialog.body, fields, errors);
}
