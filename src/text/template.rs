use super::{RichText, TextStyle};
use crate::base::{ComfortError, ComfortResult};
use std::collections::{BTreeMap, BTreeSet};

/// Named values for a template.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vars(BTreeMap<String, RichText>);

impl Vars {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with(mut self, name: &str, value: impl Into<RichText>) -> Self {
        self.0.insert(name.into(), value.into());
        self
    }
    pub fn number(self, name: &str, value: u64) -> Self {
        self.with(name, super::format::number(value))
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(String),
    Var(String),
}

/// `"{player} found {count} pearls"`. Double braces produce a literal brace.
/// Substituted values are never parsed again.
#[derive(Clone, Debug, PartialEq)]
pub struct TextTemplate(Vec<Part>);

impl TextTemplate {
    pub fn parse(source: &str) -> ComfortResult<Self> {
        let bad = |why: &str| ComfortError::validation(format!("template '{source}': {why}"));
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut chars = source.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '{' | '}' if chars.peek() == Some(&c) => {
                    chars.next();
                    text.push(c);
                }
                '{' => {
                    let mut name = String::new();
                    loop {
                        match chars.next() {
                            Some('}') => break,
                            Some(c) if c.is_ascii_lowercase() || c == '_' => name.push(c),
                            _ => return Err(bad("invalid placeholder")),
                        }
                    }
                    if name.is_empty() {
                        return Err(bad("empty placeholder"));
                    }
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    parts.push(Part::Var(name));
                }
                '}' => return Err(bad("unmatched brace")),
                c => text.push(c),
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        Ok(Self(parts))
    }

    pub fn placeholders(&self) -> BTreeSet<&str> {
        self.0
            .iter()
            .filter_map(|p| match p {
                Part::Var(name) => Some(name.as_str()),
                Part::Text(_) => None,
            })
            .collect()
    }

    /// Fails if a placeholder has no value.
    pub fn render(&self, vars: &Vars) -> ComfortResult<RichText> {
        self.0.iter().try_fold(RichText::default(), |out, part| {
            Ok(match part {
                Part::Text(text) => out.styled(text, TextStyle::default()),
                Part::Var(name) => {
                    let value = vars.0.get(name).ok_or_else(|| {
                        ComfortError::validation(format!("missing template value '{name}'"))
                    })?;
                    out.append(value.clone())
                }
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn substitutes_once_and_validates() {
        let t = TextTemplate::parse("{{x}} {name} has {count}").unwrap();
        let vars = Vars::new().with("name", "{count}").number("count", 1200);
        assert_eq!(t.render(&vars).unwrap().plain(), "{x} {count} has 1,200");
        assert!(t.render(&Vars::new()).is_err());
        for bad in ["{", "}", "{}", "{A}", "{a"] {
            assert!(TextTemplate::parse(bad).is_err(), "{bad}");
        }
    }
}
