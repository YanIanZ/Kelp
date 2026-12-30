//! Conditions between inputs of one dialog.
use super::component::*;
use super::response::Value;
use crate::base::{ComfortError, ComfortResult};
use serde::Serialize;
use std::collections::BTreeMap;

/// The message is attached to the input named first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// Two texts or passwords must be equal, for repeated entry.
    SameAs { input: String, other: String },
    /// Two texts or choices must differ.
    DiffersFrom { input: String, other: String },
    /// One number may not exceed another.
    AtMost { input: String, other: String },
    /// The sum of several numbers may not exceed a limit.
    SumAtMost { inputs: Vec<String>, limit: i64 },
    /// A text may not be empty, or a choice missing, while a toggle is on.
    RequiredWhen { input: String, toggle: String },
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Number,
    Toggle,
    Choice,
}

impl Rule {
    pub fn same_as(input: &str, other: &str) -> Self {
        Self::SameAs {
            input: input.into(),
            other: other.into(),
        }
    }
    pub fn differs_from(input: &str, other: &str) -> Self {
        Self::DiffersFrom {
            input: input.into(),
            other: other.into(),
        }
    }
    pub fn at_most(input: &str, other: &str) -> Self {
        Self::AtMost {
            input: input.into(),
            other: other.into(),
        }
    }
    pub fn sum_at_most(inputs: &[&str], limit: i64) -> Self {
        Self::SumAtMost {
            inputs: inputs.iter().map(|i| i.to_string()).collect(),
            limit,
        }
    }
    pub fn required_when(input: &str, toggle: &str) -> Self {
        Self::RequiredWhen {
            input: input.into(),
            toggle: toggle.into(),
        }
    }

    /// Every input must be visible. One in a hidden tab would never be sent, and
    /// the rule would silently not apply.
    pub(super) fn validate(&self, dialog: &Dialog) -> ComfortResult<()> {
        let kind = |name: &String| {
            let input = dialog.inputs().find(|i| i.name == *name).ok_or_else(|| {
                ComfortError::validation(format!(
                    "dialog {}: rule needs visible input '{name}'",
                    dialog.id()
                ))
            })?;
            Ok::<_, ComfortError>(match input.kind {
                InputKind::Text { .. } => Kind::Text,
                InputKind::Number { .. } | InputKind::Item { .. } => Kind::Number,
                InputKind::Toggle { .. } => Kind::Toggle,
                InputKind::Choice { .. } | InputKind::Multi { .. } => Kind::Choice,
            })
        };
        let fits = match self {
            Self::SameAs { input, other } => {
                input != other && kind(input)? == Kind::Text && kind(other)? == Kind::Text
            }
            Self::DiffersFrom { input, other } => {
                let (a, b) = (kind(input)?, kind(other)?);
                input != other && a == b && matches!(a, Kind::Text | Kind::Choice)
            }
            Self::AtMost { input, other } => {
                input != other && kind(input)? == Kind::Number && kind(other)? == Kind::Number
            }
            Self::SumAtMost { inputs, .. } => {
                let mut numbers = true;
                for input in inputs {
                    numbers &= kind(input)? == Kind::Number;
                }
                numbers && !inputs.is_empty()
            }
            Self::RequiredWhen { input, toggle } => {
                matches!(kind(input)?, Kind::Text | Kind::Choice) && kind(toggle)? == Kind::Toggle
            }
        };
        if fits {
            Ok(())
        } else {
            Err(ComfortError::validation(format!(
                "dialog {}: rule does not fit its inputs",
                dialog.id()
            )))
        }
    }

    /// Input and message if the condition is violated.
    pub(super) fn check(&self, values: &BTreeMap<String, Value>) -> Option<(String, String)> {
        // Build-time validation guarantees presence and kind. If that ever
        // breaks, the answer is refused rather than accepted unchecked.
        let number = |name: &String| match values.get(name) {
            Some(Value::Number(n)) => Some(i128::from(*n)),
            _ => None,
        };
        let empty = |name: &String| match values.get(name) {
            Some(Value::Text(t) | Value::Secret(t)) => t.trim().is_empty(),
            Some(Value::Choice(c)) => c.is_none(),
            Some(Value::Multi(m)) => m.is_empty(),
            _ => true,
        };
        let text = |name: &String| match values.get(name) {
            Some(Value::Text(t) | Value::Secret(t)) => Some(t),
            _ => None,
        };
        let (ok, input, message) = match self {
            Self::SameAs { input, other } => (
                text(input).is_some() && text(input) == text(other),
                input,
                "does not match".into(),
            ),
            Self::DiffersFrom { input, other } => (
                values.contains_key(input) && values.get(input) != values.get(other),
                input,
                "must be different".into(),
            ),
            Self::AtMost { input, other } => {
                let limit = number(other);
                (
                    number(input).zip(limit).is_some_and(|(n, max)| n <= max),
                    input,
                    format!("must be at most {}", limit.unwrap_or_default()),
                )
            }
            Self::SumAtMost { inputs, limit } => (
                inputs
                    .iter()
                    .map(number)
                    .sum::<Option<i128>>()
                    .is_some_and(|sum| sum <= i128::from(*limit)),
                inputs.first()?,
                format!("total must be at most {limit}"),
            ),
            Self::RequiredWhen { input, toggle } => (
                !empty(input) || values.get(toggle) == Some(&Value::Toggle(false)),
                input,
                "is needed".into(),
            ),
        };
        (!ok).then(|| (input.clone(), message))
    }
}
