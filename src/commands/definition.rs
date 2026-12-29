use super::parse::Call;
use crate::base::{ComfortError, ComfortResult, CommandId, PermissionId};
use crate::text::RichText;

#[derive(Clone, Debug, PartialEq)]
pub enum ArgumentKind {
    Word,
    /// Everything that follows, spaces included. Must be last.
    Text,
    Integer {
        min: i64,
        max: i64,
    },
    Toggle,
    OneOf(Vec<String>),
    Player,
    World,
    Item,
    /// Such as `90s`, `10m`, `2h` or `7d`, up to `max_ms`.
    Duration {
        max_ms: u64,
    },
    /// Tile coordinates such as `12,40`.
    Position,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Argument {
    pub(super) name: String,
    pub(super) kind: ArgumentKind,
    pub(super) required: bool,
    pub(super) default: Option<String>,
}

impl Argument {
    pub fn new(name: &str, kind: ArgumentKind) -> Self {
        Self {
            name: name.into(),
            kind,
            required: true,
            default: None,
        }
    }
    pub fn word(name: &str) -> Self {
        Self::new(name, ArgumentKind::Word)
    }
    pub fn text(name: &str) -> Self {
        Self::new(name, ArgumentKind::Text)
    }
    pub fn integer(name: &str, min: i64, max: i64) -> Self {
        Self::new(name, ArgumentKind::Integer { min, max })
    }
    pub fn one_of(name: &str, options: &[&str]) -> Self {
        Self::new(
            name,
            ArgumentKind::OneOf(options.iter().map(|o| o.to_string()).collect()),
        )
    }
    pub fn player(name: &str) -> Self {
        Self::new(name, ArgumentKind::Player)
    }
    pub fn world(name: &str) -> Self {
        Self::new(name, ArgumentKind::World)
    }
    pub fn item(name: &str) -> Self {
        Self::new(name, ArgumentKind::Item)
    }
    pub fn duration(name: &str, max_ms: u64) -> Self {
        Self::new(name, ArgumentKind::Duration { max_ms })
    }
    pub fn position(name: &str) -> Self {
        Self::new(name, ArgumentKind::Position)
    }
    pub fn optional(mut self) -> Self {
        self.required = false;
        self
    }
    /// Parsed like user input when the argument is missing.
    pub fn default(mut self, value: &str) -> Self {
        self.default = Some(value.into());
        self.optional()
    }
    pub(super) fn usage(&self) -> String {
        let hint = match &self.kind {
            ArgumentKind::Integer { min, max } => format!("{} {min}..{max}", self.name),
            ArgumentKind::OneOf(options) => options.join("|"),
            ArgumentKind::Text => format!("{}...", self.name),
            ArgumentKind::Position => format!("{} x,y", self.name),
            _ => self.name.clone(),
        };
        if self.required {
            format!("<{hint}>")
        } else {
            format!("[{hint}]")
        }
    }
}

pub(super) type Handler<C> = Box<dyn Fn(&mut C, &Call) -> ComfortResult<RichText> + Send + Sync>;

/// Command or group of subcommands.
pub struct Command<C> {
    pub(super) name: String,
    pub(super) about: String,
    pub(super) aliases: Vec<String>,
    pub(super) permission: Option<PermissionId>,
    pub(super) cooldown_ms: u64,
    pub(super) arguments: Vec<Argument>,
    pub(super) flags: Vec<String>,
    pub(super) examples: Vec<String>,
    pub(super) subcommands: Vec<Command<C>>,
    pub(super) handler: Option<Handler<C>>,
}

impl<C> Command<C> {
    pub fn new(name: &str, about: &str) -> Self {
        Self {
            name: name.into(),
            about: about.into(),
            aliases: Vec::new(),
            permission: None,
            cooldown_ms: 0,
            arguments: Vec::new(),
            flags: Vec::new(),
            examples: Vec::new(),
            subcommands: Vec::new(),
            handler: None,
        }
    }
    pub fn alias(mut self, alias: &str) -> Self {
        self.aliases.push(alias.into());
        self
    }
    /// Subcommands require the permissions of all their parents as well.
    pub fn requires(mut self, permission: PermissionId) -> Self {
        self.permission = Some(permission);
        self
    }
    pub fn cooldown(mut self, ms: u64) -> Self {
        self.cooldown_ms = ms;
        self
    }
    pub fn argument(mut self, argument: Argument) -> Self {
        self.arguments.push(argument);
        self
    }
    /// Switch written as `--name`, anywhere before a trailing text. Read it with
    /// [`Call::flag`].
    pub fn flag(mut self, name: &str) -> Self {
        self.flags.push(name.into());
        self
    }
    /// Example arguments, shown in help and checked at registration.
    pub fn example(mut self, line: &str) -> Self {
        self.examples.push(line.into());
        self
    }
    pub fn subcommand(mut self, command: Self) -> Self {
        self.subcommands.push(command);
        self
    }
    pub fn run(
        mut self,
        handler: impl Fn(&mut C, &Call) -> ComfortResult<RichText> + Send + Sync + 'static,
    ) -> Self {
        self.handler = Some(Box::new(handler));
        self
    }

    pub(super) fn answers_to(&self, name: &str) -> bool {
        self.name == name || self.aliases.iter().any(|a| a == name)
    }
    pub(super) fn validate(&self, depth: u8) -> ComfortResult<()> {
        let fail = |why: String| {
            Err(ComfortError::validation(format!(
                "command '{}': {why}",
                self.name
            )))
        };
        for name in std::iter::once(&self.name).chain(&self.aliases) {
            CommandId::parse(name)?;
        }
        if depth > 3 {
            return fail("nested too deeply".into());
        }
        if self.handler.is_some() != self.subcommands.is_empty()
            || (!self.subcommands.is_empty()
                && !(self.arguments.is_empty() && self.flags.is_empty()))
        {
            return fail("needs either a handler or subcommands".into());
        }
        for (i, flag) in self.flags.iter().enumerate() {
            CommandId::parse(flag)?;
            if self.flags[..i].contains(flag) {
                return fail(format!("duplicate flag '{flag}'"));
            }
        }
        let mut optional = false;
        for (i, a) in self.arguments.iter().enumerate() {
            if self.arguments[..i].iter().any(|b| b.name == a.name) {
                return fail(format!("duplicate argument '{}'", a.name));
            }
            if a.required && optional {
                return fail("a required argument follows an optional one".into());
            }
            optional |= !a.required;
            if a.kind == ArgumentKind::Text && i + 1 != self.arguments.len() {
                return fail("text must be the last argument".into());
            }
            if let (ArgumentKind::Integer { min, max }, true) = (
                &a.kind,
                matches!(a.kind, ArgumentKind::Integer { min, max } if min > max),
            ) {
                return fail(format!("empty range {min}..{max}"));
            }
            if let Some(default) = &a.default {
                super::parse::check_literal(a, default)?;
            }
        }
        for (i, sub) in self.subcommands.iter().enumerate() {
            let names = || std::iter::once(&sub.name).chain(&sub.aliases);
            if self.subcommands[..i]
                .iter()
                .any(|s| names().any(|n| s.answers_to(n)))
            {
                return fail(format!("duplicate subcommand '{}'", sub.name));
            }
            sub.validate(depth + 1)?;
        }
        Ok(())
    }
}
