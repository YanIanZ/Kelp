use super::definition::*;
use super::parse::*;
use crate::base::{
    AccountId, ComfortError, ComfortResult, Cooldowns, PermissionId, PlayerId, RateLimiter, Ring,
};
use crate::text::RichText;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Actor {
    /// Local operator. Holds every permission and has no cooldowns.
    Console,
    Player {
        player: PlayerId,
        account: AccountId,
    },
}

/// Services for one execution.
pub struct Environment<'a> {
    pub directory: &'a dyn Directory,
    /// Consulted for players only.
    pub authorize: &'a dyn Fn(Actor, &PermissionId) -> bool,
    pub now: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandAudit {
    pub at: u64,
    pub actor: Actor,
    /// Command path without arguments, which may be private.
    pub path: String,
    pub outcome: Result<(), &'static str>,
}

type Middleware = Box<dyn Fn(&Call) -> ComfortResult<()> + Send + Sync>;

pub struct Commands<C> {
    commands: Vec<Command<C>>,
    middleware: Vec<Middleware>,
    cooldowns: Cooldowns<(PlayerId, String)>,
    limiter: RateLimiter<PlayerId>,
    audit: Ring<CommandAudit>,
}

struct Found<'a, C> {
    command: &'a Command<C>,
    path: String,
    /// Tokens consumed by names.
    used: usize,
    allowed: bool,
}

impl<C> Commands<C> {
    pub fn new(audit_entries: usize) -> Self {
        Self {
            commands: Vec::new(),
            middleware: Vec::new(),
            cooldowns: Cooldowns::new(100_000),
            limiter: RateLimiter::new(5, 500, 100_000).expect("positive limits"),
            audit: Ring::new(audit_entries),
        }
    }
    pub fn register(&mut self, command: Command<C>) -> ComfortResult<()> {
        command.validate(1)?;
        let taken = std::iter::once(&command.name)
            .chain(&command.aliases)
            .find(|n| self.commands.iter().any(|c| c.answers_to(n)));
        if let Some(name) = taken {
            return Err(ComfortError::conflict(format!(
                "duplicate command '{name}'"
            )));
        }
        self.commands.push(command);
        Ok(())
    }
    /// Runs before every handler, in registration order. An error stops the command.
    pub fn middleware(
        &mut self,
        check: impl Fn(&Call) -> ComfortResult<()> + Send + Sync + 'static,
    ) {
        self.middleware.push(Box::new(check));
    }
    pub fn audit(&self) -> &Ring<CommandAudit> {
        &self.audit
    }

    /// Parses and runs a line. Every attempt at a known command is audited.
    pub fn execute(
        &mut self,
        context: &mut C,
        env: &Environment,
        actor: Actor,
        line: &str,
    ) -> ComfortResult<RichText> {
        if let Actor::Player { player, .. } = actor {
            if !self.limiter.allow(&player, env.now) {
                return Err(ComfortError::rate_limited("too many commands, slow down"));
            }
        }
        let line = line.trim().strip_prefix('/').unwrap_or(line.trim());
        let tokens = tokenize(line)?;
        let (path, result) = {
            // An unauthorized command looks exactly like a missing one.
            let missing = || ComfortError::not_found("unknown command, try /help");
            let f = find(&self.commands, &tokens, actor, env).ok_or_else(missing)?;
            if !f.allowed {
                (f.path, Err(missing()))
            } else {
                let path = f.path.clone();
                let result = prepare(&f, line, &tokens, env, actor)
                    .and_then(|call| {
                        self.middleware.iter().try_for_each(|m| m(&call))?;
                        Ok(call)
                    })
                    .and_then(|call| {
                        // Checked last, so that a mistyped command costs nothing.
                        if let (Actor::Player { player, .. }, true) =
                            (actor, f.command.cooldown_ms > 0)
                        {
                            self.cooldowns.start(
                                (player, path.clone()),
                                env.now,
                                f.command.cooldown_ms,
                            )?;
                        }
                        let handler = f
                            .command
                            .handler
                            .as_ref()
                            .ok_or_else(|| ComfortError::internal("no handler"))?;
                        handler(context, &call)
                    });
                (path, result)
            }
        };
        self.audit.push(CommandAudit {
            at: env.now,
            actor,
            path,
            outcome: result.as_ref().map(drop).map_err(|e| e.code()),
        });
        result
    }

    /// Every command with a handler, and whether it or a parent needs a permission.
    #[cfg(test)]
    pub(crate) fn guarded(&self) -> Vec<(String, bool)> {
        fn walk<C>(all: &[Command<C>], above: &str, held: bool, out: &mut Vec<(String, bool)>) {
            for c in all {
                let path = format!("{above}{}", c.name);
                let held = held || c.permission.is_some();
                walk(&c.subcommands, &format!("{path} "), held, out);
                if c.handler.is_some() {
                    out.push((path, held));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.commands, "", false, &mut out);
        out
    }

    /// Commands the actor may use, or details of one.
    pub fn help(&self, env: &Environment, actor: Actor, path: &str) -> ComfortResult<Vec<String>> {
        let list = |commands: &[Command<C>], prefix: &str| {
            commands
                .iter()
                .filter(|c| {
                    actor == Actor::Console
                        || c.permission
                            .as_ref()
                            .is_none_or(|p| (env.authorize)(actor, p))
                })
                .map(|c| format!("{} - {}", usage(prefix, c), c.about))
                .collect::<Vec<_>>()
        };
        let tokens = tokenize(path)?;
        if tokens.is_empty() {
            return Ok(list(&self.commands, "/"));
        }
        let found = find(&self.commands, &tokens, actor, env)
            .filter(|f| f.allowed && f.used == tokens.len())
            .ok_or_else(|| ComfortError::not_found("unknown command"))?;
        let c = found.command;
        let parent = found.path.strip_suffix(&c.name).unwrap_or_default();
        let mut lines = vec![format!("{} - {}", usage(&format!("/{parent}"), c), c.about)];
        if !c.aliases.is_empty() {
            lines.push(format!("Aliases: {}", c.aliases.join(", ")));
        }
        lines.extend(
            c.examples
                .iter()
                .map(|e| format!("Example: /{} {e}", found.path)),
        );
        lines.extend(list(&c.subcommands, &format!("/{} ", found.path)));
        Ok(lines)
    }

    /// Command the actor probably meant. Only names they may use are considered,
    /// so it reveals nothing about others.
    pub fn closest(&self, env: &Environment, actor: Actor, line: &str) -> Option<&str> {
        let typed = line.trim().trim_start_matches('/');
        let typed = typed.split(' ').next()?.to_lowercase();
        // One mistake in a short word, two in a longer one.
        let allowed = if typed.chars().count() <= 4 { 1 } else { 2 };
        self.commands
            .iter()
            .filter(|c| {
                actor == Actor::Console
                    || c.permission
                        .as_ref()
                        .is_none_or(|p| (env.authorize)(actor, p))
            })
            .map(|c| (distance(&typed, &c.name), c.name.as_str()))
            .filter(|(d, _)| (1..=allowed).contains(d))
            .min()
            .map(|(_, name)| name)
    }

    /// Completions for the last word of an unfinished line.
    pub fn complete(&self, env: &Environment, actor: Actor, line: &str) -> Vec<String> {
        let line = line
            .trim_start()
            .strip_prefix('/')
            .unwrap_or(line.trim_start());
        let Ok(mut tokens) = tokenize(line) else {
            return Vec::new();
        };
        let prefix = if line.is_empty() || line.ends_with(' ') {
            String::new()
        } else {
            tokens.pop().map_or(String::new(), |t| t.text)
        };
        let folded = prefix.to_lowercase();
        let names = |commands: &[Command<C>]| {
            commands
                .iter()
                .filter(|c| {
                    actor == Actor::Console
                        || c.permission
                            .as_ref()
                            .is_none_or(|p| (env.authorize)(actor, p))
                })
                .map(|c| c.name.clone())
                .filter(|n| n.starts_with(&folded))
                .collect::<Vec<_>>()
        };
        if tokens.is_empty() {
            return names(&self.commands);
        }
        let Some(found) = find(&self.commands, &tokens, actor, env).filter(|f| f.allowed) else {
            return Vec::new();
        };
        if !found.command.subcommands.is_empty() {
            return if found.used == tokens.len() {
                names(&found.command.subcommands)
            } else {
                Vec::new()
            };
        }
        let c = found.command;
        // Errors only mean an unknown flag earlier in the line.
        let Ok((given, used)) = split_flags(&c.flags, &c.arguments, line, &tokens[found.used..])
        else {
            return Vec::new();
        };
        if prefix.starts_with("--") {
            let open = c.flags.iter().filter(|f| !used.contains(*f));
            return open
                .map(|f| format!("--{f}"))
                .filter(|f| f.starts_with(&folded))
                .collect();
        }
        let Some(argument) = c.arguments.get(given.len()) else {
            return Vec::new();
        };
        let fixed: Vec<String> = match &argument.kind {
            ArgumentKind::OneOf(options) => options.clone(),
            ArgumentKind::Toggle => vec!["on".into(), "off".into()],
            kind @ (ArgumentKind::Player | ArgumentKind::World | ArgumentKind::Item) => {
                return env.directory.suggest(kind, &prefix)
            }
            _ => Vec::new(),
        };
        fixed
            .into_iter()
            .filter(|o| o.to_lowercase().starts_with(&folded))
            .collect()
    }
}

/// Edits between two words, where swapping neighbours counts once. Long input is
/// not compared, because the work grows with the product of both lengths.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len() > 32 || b.len() > 64 {
        return usize::MAX;
    }
    let mut rows = vec![(0..=b.len()).collect::<Vec<_>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let above = &rows[i - 1];
            let mut best = (above[j] + 1)
                .min(row[j - 1] + 1)
                .min(above[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            row.push(best);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

fn usage<C>(prefix: &str, c: &Command<C>) -> String {
    let mut parts = vec![format!("{prefix}{}", c.name)];
    parts.extend(c.arguments.iter().map(Argument::usage));
    // Flags must come before a trailing text to be recognized.
    let text = c.arguments.last().map(|a| &a.kind) == Some(&ArgumentKind::Text);
    let at = parts.len() - usize::from(text);
    parts.splice(at..at, c.flags.iter().map(|f| format!("[--{f}]")));
    if !c.subcommands.is_empty() {
        parts.push("<subcommand>".into());
    }
    parts.join(" ")
}

fn prepare<C>(
    f: &Found<C>,
    line: &str,
    tokens: &[Token],
    env: &Environment,
    actor: Actor,
) -> ComfortResult<Call> {
    let c = f.command;
    if c.handler.is_none() {
        let names: Vec<_> = c.subcommands.iter().map(|s| s.name.as_str()).collect();
        return Err(ComfortError::validation(format!(
            "expected one of {}",
            names.join(", ")
        )));
    }
    let parsed =
        split_flags(&c.flags, &c.arguments, line, &tokens[f.used..]).and_then(|(tokens, flags)| {
            let values = arguments(&c.arguments, line, &tokens, env.directory)?;
            Ok((values, flags))
        });
    let (values, flags) = parsed.map_err(|e| {
        let parent = f.path.strip_suffix(&c.name).unwrap_or_default();
        ComfortError::new(
            e.kind(),
            format!(
                "{}. Usage: {}",
                e.message(),
                usage(&format!("/{parent}"), c)
            ),
        )
    })?;
    Ok(Call {
        actor,
        path: f.path.clone(),
        now: env.now,
        values,
        flags,
    })
}

fn find<'a, C>(
    commands: &'a [Command<C>],
    tokens: &[Token],
    actor: Actor,
    env: &Environment,
) -> Option<Found<'a, C>> {
    let mut level = commands;
    let mut found: Option<Found<C>> = None;
    for (i, token) in tokens.iter().enumerate() {
        let name = token.text.to_lowercase();
        let Some(command) = level.iter().find(|c| c.answers_to(&name)) else {
            break;
        };
        let before = found.take();
        let allowed = actor == Actor::Console
            || command
                .permission
                .as_ref()
                .is_none_or(|p| (env.authorize)(actor, p));
        found = Some(Found {
            path: before.as_ref().map_or(command.name.clone(), |f| {
                format!("{} {}", f.path, command.name)
            }),
            allowed: allowed && before.is_none_or(|f| f.allowed),
            command,
            used: i + 1,
        });
        level = &command.subcommands;
    }
    found
}
