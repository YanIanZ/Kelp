//! `kelp-server dev ...`: offline tools for developers. They open no network
//! listener, use only the fixtures in [`crate::testing`] and files named on the
//! command line, and write below `target/kelp-dev` unless told otherwise.
mod args;
mod benchmark;
mod checks;
mod content;
mod simulation;
mod worlds;

use crate::base::{ComfortError, ComfortResult};
use args::Args;

pub use simulation::{simulate, Summary};

type Tool = fn(&Args) -> ComfortResult<()>;

const TOOLS: &[(&str, &str, Tool)] = &[
    (
        "dialog-preview",
        "[--format text|html|native|json] [--out FILE]",
        content::dialog_preview,
    ),
    (
        "dialog-test",
        "answer the demonstration dialog, including forged answers",
        checks::dialog,
    ),
    (
        "world-generate",
        "[--preset NAME] [--seed N] [--size WxH] [--structures] [--features] [--out FILE]",
        worlds::generate,
    ),
    (
        "world-preview",
        "[--in FILE | generation options] [--scale N] [--out FILE.png]",
        worlds::preview,
    ),
    ("world-inspect", "--in FILE", worlds::inspect),
    ("world-format", "[--rounds N]", worlds::format),
    (
        "world-export",
        "--in DATABASE --world NAME --out FILE.kwrld",
        checks::export,
    ),
    (
        "world-import",
        "--root DIR --in FILE.kwrld --as NAME: a new world without owner and goods",
        checks::import,
    ),
    (
        "world-validate",
        "[--in FILE | --seeds N]",
        worlds::validate,
    ),
    ("world-compare", "--in FILE --with FILE", worlds::compare),
    (
        "world-gallery",
        "[--preset NAME] [--count N] [--seed N] [--size WxH] [--structures] [--features] [--scale N] [--out FILE.png]",
        worlds::gallery,
    ),
    (
        "world-diff",
        "--in FILE --with FILE [--scale N] [--out FILE.png]",
        worlds::difference,
    ),
    (
        "world-survey",
        "[--in FILE | [--preset NAME] [--seed N] [--size WxH] [--structures] [--features] [--min-reachable N] [--min-caves N] [--attempts N]]",
        worlds::survey,
    ),
    (
        "dialog-lint",
        "what a native client cannot show",
        content::dialog_lint,
    ),
    (
        "permission-explain",
        "[--in FILE] [--account N] [--world NAME]",
        content::permission_explain,
    ),
    ("item-validate", "[--in FILE]", content::item_validate),
    (
        "nemo-verify",
        "--in DIRECTORY --key HEX --release HEX",
        content::nemo_verify,
    ),
    (
        "item-inspect",
        "--find TEXT [--in FILE]",
        content::item_inspect,
    ),
    (
        "inventory-test",
        "random conserving operations",
        checks::inventory,
    ),
    (
        "economy-test",
        "exchange, retry, refund, audit",
        checks::economy,
    ),
    ("command-test", "[--line TEXT]", checks::command),
    (
        "permission-test",
        "roles, denies, escalation",
        checks::permission,
    ),
    (
        "event-trace",
        "events of the simulation in order",
        checks::events,
    ),
    ("config-check", "[--in FILE]", content::config_check),
    ("fixture-generate", "[--out DIR]", content::fixtures),
    (
        "simulation",
        "[--players N] [--ticks N] [--seed N]",
        checks::simulate,
    ),
    ("benchmark", "[--quick]", benchmark::run),
    (
        "ledger-inspect",
        "--in FILE: audit a copy of kelp.redb or of an old ledger.wal",
        checks::ledger,
    ),
    (
        "ledger-migrate",
        "--root DIR [--apply]: move ledger.wal and account files into the database",
        checks::migrate,
    ),
    (
        "backup",
        "--root DIR --to DIR: copy the database of a stopped server",
        checks::backup,
    ),
    (
        "restore",
        "--from FILE [--root DIR]: check a backup, and make a new directory from it",
        checks::restore,
    ),
    (
        "recovery-test",
        "kill and recover the economy log",
        checks::recovery,
    ),
];

/// Runs one tool. `arguments` excludes the leading `dev`.
pub fn run(arguments: &[String]) -> ComfortResult<()> {
    let Some((name, rest)) = arguments.split_first() else {
        println!("usage: kelp-server dev TOOL [OPTIONS]\n");
        TOOLS
            .iter()
            .for_each(|(name, usage, _)| println!("  {name:<17} {usage}"));
        return Ok(());
    };
    let (_, usage, tool) = TOOLS
        .iter()
        .find(|(tool, ..)| tool == name)
        .ok_or_else(|| {
            ComfortError::not_found(format!("unknown tool '{name}', run 'dev' for a list"))
        })?;
    let args = Args::parse(rest, usage)?;
    tool(&args)?;
    args.finish()
}
