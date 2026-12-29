use super::definition::{Argument, ArgumentKind};
use super::registry::Actor;
use crate::base::{ComfortError, ComfortResult, ItemId, PlayerId, TilePos, WorldId};
use std::collections::{BTreeMap, BTreeSet};

/// Longest accepted command line.
const MAX_LINE: usize = 512;

/// Resolves names typed by users.
pub trait Directory {
    fn player(&self, name: &str) -> Option<PlayerId>;
    fn item(&self, name: &str) -> Option<ItemId>;
    /// Up to about ten completions. `kind` is a player, world or item argument.
    fn suggest(&self, kind: &ArgumentKind, prefix: &str) -> Vec<String>;
}

/// Directory without players or items.
pub struct NoDirectory;
impl Directory for NoDirectory {
    fn player(&self, _: &str) -> Option<PlayerId> {
        None
    }
    fn item(&self, _: &str) -> Option<ItemId> {
        None
    }
    fn suggest(&self, _: &ArgumentKind, _: &str) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Integer(i64),
    Toggle(bool),
    Player(PlayerId),
    World(WorldId),
    Item(ItemId),
    /// Milliseconds.
    Duration(u64),
    Position(TilePos),
}

/// Validated invocation passed to a handler.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub actor: Actor,
    /// Full name, such as `world info`.
    pub path: String,
    pub now: u64,
    pub(super) values: BTreeMap<String, Value>,
    pub(super) flags: BTreeSet<String>,
}

macro_rules! getter {
    ($name:ident, $try_name:ident, $variant:ident, $ty:ty, $v:ident => $e:expr) => {
        pub fn $name(&self, name: &str) -> ComfortResult<$ty> {
            self.$try_name(name)
                .ok_or_else(|| ComfortError::internal(format!("argument '{name}' was not given")))
        }
        pub fn $try_name(&self, name: &str) -> Option<$ty> {
            match self.values.get(name) {
                Some(Value::$variant($v)) => Some($e),
                _ => None,
            }
        }
    };
}

impl Call {
    getter!(text, try_text, Text, &str, v => v);
    getter!(integer, try_integer, Integer, i64, v => *v);
    getter!(toggle, try_toggle, Toggle, bool, v => *v);
    getter!(player, try_player, Player, PlayerId, v => *v);
    getter!(world, try_world, World, &WorldId, v => v);
    getter!(item, try_item, Item, ItemId, v => *v);
    getter!(duration, try_duration, Duration, u64, v => *v);
    getter!(position, try_position, Position, TilePos, v => *v);
    pub fn flag(&self, name: &str) -> bool {
        self.flags.contains(name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub text: String,
    /// Byte offset in the line, for arguments that keep their spacing.
    pub start: usize,
}

/// Splits at spaces. Double quotes group words and `\` escapes a character
/// inside them.
pub fn tokenize(line: &str) -> ComfortResult<Vec<Token>> {
    if line.len() > MAX_LINE {
        return Err(ComfortError::limit_exceeded("command is too long"));
    }
    if line.chars().any(char::is_control) {
        return Err(ComfortError::validation(
            "command contains unsupported characters",
        ));
    }
    let mut tokens = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if c == ' ' {
            chars.next();
            continue;
        }
        let mut text = String::new();
        if c == '"' {
            chars.next();
            loop {
                match chars.next().map(|(_, c)| c) {
                    Some('"') => break,
                    Some('\\') => text.extend(chars.next().map(|(_, c)| c)),
                    Some(c) => text.push(c),
                    None => return Err(ComfortError::validation("missing closing quote")),
                }
            }
            if chars.peek().is_some_and(|(_, c)| *c != ' ') {
                return Err(ComfortError::validation(
                    "expected a space after the closing quote",
                ));
            }
        } else {
            while let Some((_, c)) = chars.next_if(|(_, c)| *c != ' ') {
                text.push(c);
            }
        }
        tokens.push(Token { text, start });
    }
    Ok(tokens)
}

/// Separates `--flags` from arguments. A trailing text starts where its first
/// word is and keeps everything after it, including words that look like flags.
pub(super) fn split_flags(
    known: &[String],
    spec: &[Argument],
    line: &str,
    tokens: &[Token],
) -> ComfortResult<(Vec<Token>, BTreeSet<String>)> {
    let mut flags = BTreeSet::new();
    if known.is_empty() {
        return Ok((tokens.to_vec(), flags));
    }
    let text = spec.iter().position(|a| a.kind == ArgumentKind::Text);
    let mut rest = Vec::with_capacity(tokens.len());
    for token in tokens {
        // A quoted word is never a flag.
        let quoted = line[token.start..].starts_with('"');
        let in_text = text.is_some_and(|t| rest.len() > t);
        match token.text.strip_prefix("--") {
            Some(name) if !quoted && !in_text => {
                if !known.iter().any(|k| k == name) {
                    return Err(ComfortError::validation(format!("unknown option --{name}")));
                }
                flags.insert(name.to_owned());
            }
            _ => rest.push(token.clone()),
        }
    }
    Ok((rest, flags))
}

/// `1h30m`, with units from largest to smallest and each used once.
fn duration(text: &str) -> Option<u64> {
    let units = [
        ('d', 86_400_000),
        ('h', 3_600_000),
        ('m', 60_000),
        ('s', 1000),
    ];
    let (mut total, mut rest, mut from) = (0u64, text, 0);
    while !rest.is_empty() {
        let end = rest.find(|c: char| !c.is_ascii_digit())?;
        let unit = rest[end..].chars().next()?;
        let index = units.iter().position(|(u, _)| *u == unit)?;
        if index < from {
            return None;
        }
        let amount: u64 = rest[..end].parse().ok()?;
        total = total.checked_add(amount.checked_mul(units[index].1)?)?;
        from = index + 1;
        rest = &rest[end + 1..];
    }
    (total > 0).then_some(total)
}

pub(super) fn arguments(
    spec: &[Argument],
    line: &str,
    tokens: &[Token],
    directory: &dyn Directory,
) -> ComfortResult<BTreeMap<String, Value>> {
    let mut values = BTreeMap::new();
    let mut tokens = tokens.iter();
    for a in spec {
        let given = tokens.next();
        let text = match (given, &a.default) {
            // Unquoted trailing text keeps its original spacing.
            (Some(t), _) if a.kind == ArgumentKind::Text && tokens.len() > 0 => {
                tokens = [].iter();
                line[t.start..].trim_end().to_owned()
            }
            (Some(t), _) => t.text.clone(),
            (None, Some(default)) => default.clone(),
            (None, None) if a.required => {
                return Err(ComfortError::validation(format!("missing {}", a.usage())))
            }
            (None, None) => continue,
        };
        values.insert(a.name.clone(), value(a, &text, directory)?);
    }
    if let Some(extra) = tokens.next() {
        return Err(ComfortError::validation(format!(
            "unexpected '{}'",
            extra.text
        )));
    }
    Ok(values)
}

fn value(a: &Argument, text: &str, directory: &dyn Directory) -> ComfortResult<Value> {
    let bad = |what: &str| ComfortError::validation(format!("{}: {what}", a.name));
    let unknown = |what: &str| ComfortError::not_found(format!("no {what} named '{text}'"));
    Ok(match &a.kind {
        ArgumentKind::Word | ArgumentKind::Text => Value::Text(text.to_owned()),
        ArgumentKind::Integer { min, max } => text
            .parse()
            .ok()
            .filter(|n| (min..=max).contains(&n))
            .map(Value::Integer)
            .ok_or_else(|| bad(&format!("expected a number from {min} to {max}")))?,
        ArgumentKind::Toggle => match text {
            "on" | "yes" | "true" => Value::Toggle(true),
            "off" | "no" | "false" => Value::Toggle(false),
            _ => return Err(bad("expected on or off")),
        },
        ArgumentKind::OneOf(options) => options
            .iter()
            .find(|o| o.eq_ignore_ascii_case(text))
            .map(|o| Value::Text(o.clone()))
            .ok_or_else(|| bad(&format!("expected one of {}", options.join(", "))))?,
        ArgumentKind::Duration { max_ms } => duration(text)
            .filter(|ms| ms <= max_ms)
            .map(Value::Duration)
            .ok_or_else(|| {
                let max = crate::text::format::duration(*max_ms);
                bad(&format!("expected a time such as 10m, up to {max}"))
            })?,
        ArgumentKind::Position => text
            .split_once(',')
            .and_then(|(x, y)| Some(TilePos::new(x.parse().ok()?, y.parse().ok()?)))
            .map(Value::Position)
            .ok_or_else(|| bad("expected coordinates such as 12,40"))?,
        ArgumentKind::Player => Value::Player(
            directory
                .player(text)
                .ok_or_else(|| unknown("online player"))?,
        ),
        ArgumentKind::World => {
            Value::World(WorldId::parse(text).map_err(|_| bad("not a valid world name"))?)
        }
        ArgumentKind::Item => Value::Item(directory.item(text).ok_or_else(|| unknown("item"))?),
    })
}

/// Checks a default at registration. Names are resolved at run time only.
pub(super) fn check_literal(a: &Argument, text: &str) -> ComfortResult<()> {
    match a.kind {
        ArgumentKind::Player | ArgumentKind::Item => Ok(()),
        _ => value(a, text, &NoDirectory).map(drop),
    }
}
