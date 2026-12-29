//! Translation catalogs with fallback, plural forms and completeness checks.
use super::{RichText, TextTemplate, Vars};
use crate::base::{schema::Schema, ComfortError, ComfortResult, DefId};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Language tag such as `en` or `id`.
pub type Language = DefId;

const SCHEMA: Schema = Schema {
    kind: "kelp-translations",
    migrations: &[],
    max_bytes: 4 * 1024 * 1024,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluralRule {
    /// English and similar: `one` applies to exactly 1.
    #[default]
    OneOther,
    /// Indonesian and similar: no plural distinction.
    Other,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawEntry {
    Single(String),
    Plural { one: Option<String>, other: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCatalog {
    language: Language,
    #[serde(default)]
    plural: PluralRule,
    messages: BTreeMap<String, RawEntry>,
}

struct Entry {
    one: Option<TextTemplate>,
    other: TextTemplate,
}

struct Catalog {
    plural: PluralRule,
    entries: BTreeMap<String, Entry>,
}

/// A defect found by [`Localization::audit`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocaleIssue {
    Missing { language: Language, key: String },
    Unknown { language: Language, key: String },
    Placeholders { language: Language, key: String },
}

pub struct Localization {
    fallback: Language,
    catalogs: BTreeMap<Language, Catalog>,
}

impl Localization {
    pub fn new(fallback_document: &[u8]) -> ComfortResult<Self> {
        let (language, catalog) = parse(fallback_document)?;
        Ok(Self {
            catalogs: BTreeMap::from([(language.clone(), catalog)]),
            fallback: language,
        })
    }
    pub fn add(&mut self, document: &[u8]) -> ComfortResult<()> {
        let (language, catalog) = parse(document)?;
        if self.catalogs.contains_key(&language) {
            return Err(ComfortError::conflict(format!(
                "duplicate language {language}"
            )));
        }
        self.catalogs.insert(language, catalog);
        Ok(())
    }
    pub fn languages(&self) -> impl Iterator<Item = &Language> {
        self.catalogs.keys()
    }

    /// Resolves the player's language, then the fallback. An unknown key is an
    /// error because it is a programming mistake.
    pub fn render(
        &self,
        language: &Language,
        key: &str,
        count: Option<u64>,
        vars: &Vars,
    ) -> ComfortResult<RichText> {
        let (catalog, entry) = [language, &self.fallback]
            .into_iter()
            .find_map(|l| {
                let catalog = self.catalogs.get(l)?;
                Some((catalog, catalog.entries.get(key)?))
            })
            .ok_or_else(|| ComfortError::not_found(format!("translation '{key}'")))?;
        let template = match &entry.one {
            Some(one) if catalog.plural == PluralRule::OneOther && count == Some(1) => one,
            _ => &entry.other,
        };
        match count {
            Some(n) => template.render(&vars.clone().number("count", n)),
            None => template.render(vars),
        }
    }

    /// Compares every catalog with the fallback.
    pub fn audit(&self) -> Vec<LocaleIssue> {
        let base = &self.catalogs[&self.fallback].entries;
        let mut issues = Vec::new();
        for (language, catalog) in &self.catalogs {
            for (key, entry) in base {
                let (language, key) = (language.clone(), key.clone());
                match catalog.entries.get(&key) {
                    None => issues.push(LocaleIssue::Missing { language, key }),
                    Some(t) if t.other.placeholders() != entry.other.placeholders() => {
                        issues.push(LocaleIssue::Placeholders { language, key })
                    }
                    Some(_) => {}
                }
            }
            for key in catalog.entries.keys().filter(|k| !base.contains_key(*k)) {
                issues.push(LocaleIssue::Unknown {
                    language: language.clone(),
                    key: key.clone(),
                });
            }
        }
        issues
    }
}

fn parse(document: &[u8]) -> ComfortResult<(Language, Catalog)> {
    let raw: RawCatalog = SCHEMA.decode(document)?;
    let mut entries = BTreeMap::new();
    for (key, value) in raw.messages {
        let (one, other) = match value {
            RawEntry::Single(other) => (None, other),
            RawEntry::Plural { one, other } => (one, other),
        };
        entries.insert(
            key,
            Entry {
                one: one.map(|s| TextTemplate::parse(&s)).transpose()?,
                other: TextTemplate::parse(&other)?,
            },
        );
    }
    Ok((
        raw.language,
        Catalog {
            plural: raw.plural,
            entries,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(language: &str, plural: &str, messages: &str) -> Vec<u8> {
        format!(r#"{{"kind":"kelp-translations","version":1,"data":{{"language":"{language}","plural":"{plural}","messages":{messages}}}}}"#).into_bytes()
    }

    #[test]
    fn falls_back_pluralizes_and_audits() {
        let en =
            r#"{"hi":"Hi {name}","pearl":{"one":"a pearl","other":"{count} pearls"},"bye":"Bye"}"#;
        let id = r#"{"hi":"Hai {nama}","pearl":"{count} mutiara","extra":"x"}"#;
        let mut l = Localization::new(&doc("en", "one_other", en)).unwrap();
        l.add(&doc("id", "other", id)).unwrap();
        assert!(l.add(&doc("id", "other", id)).is_err());
        let (en, id) = (DefId::parse("en").unwrap(), DefId::parse("id").unwrap());
        let get = |lang, key, n| l.render(lang, key, n, &Vars::new()).map(|t| t.plain());
        assert_eq!(get(&en, "pearl", Some(1)).unwrap(), "a pearl");
        assert_eq!(get(&en, "pearl", Some(2)).unwrap(), "2 pearls");
        assert_eq!(get(&id, "pearl", Some(1)).unwrap(), "1 mutiara");
        assert_eq!(get(&id, "bye", None).unwrap(), "Bye");
        assert!(get(&id, "nope", None).is_err());
        assert_eq!(l.audit().len(), 3);
    }
}
