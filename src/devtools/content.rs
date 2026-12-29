use super::args::{write, Args};
use crate::base::{config::KelpConfig, ComfortError, ComfortResult};
use crate::dialogs::render::{
    native_issues, HtmlRenderer, JsonRenderer, NativeRenderer, Renderer, TextRenderer,
};
use crate::dialogs::{Choice, ChoiceStyle, Dialog, NoticeKind};
use crate::items::ItemCatalog;
use crate::permissions::{Decision, PermissionCatalog, Permissions, RoleBuilder, Scope};
use crate::testing;
use crate::text::{RichText, TextColor};

/// Original demonstration dialog. `rich` adds components without a native form.
pub(super) fn demo(rich: bool) -> ComfortResult<Dialog> {
    let fruit = vec![
        Choice::new("wrap", "Kelp Wrap"),
        Choice::new("driftwood", "Driftwood"),
    ];
    Dialog::new("demo.trader")
        .title(RichText::new("Tide ").colored("Trader", TextColor::Gold))
        .icon(testing::item(testing::DRIFTWOOD))
        .notice(NoticeKind::Info, "Demonstration only. Nothing is sold.")
        .text("Pick an amount and confirm.")
        .item(testing::item(testing::KELP_WRAP), 1, "Kelp Wrap for 5 P")
        .divider()
        .progress("Stock", 30, 40)
        .number("amount", "Amount", 1, 1, 20)
        .when(rich, |d| {
            d.choice("goods", "Goods", ChoiceStyle::Dropdown, fruit, Some("wrap"))
                .toggle("gift", "Wrap as a gift", false)
                .table(
                    ["Amount", "Price"],
                    vec![
                        vec!["1".into(), "5 P".into()],
                        vec!["10".into(), "45 P".into()],
                    ],
                )
        })
        .confirm_button("buy", "Buy")
        .close_button("Leave")
        .build()
}

pub(super) fn dialog_preview(args: &Args) -> ComfortResult<()> {
    let format = args.text("format")?.unwrap_or("text");
    let renderer: &dyn Renderer = match format {
        "text" => &TextRenderer,
        "html" => &HtmlRenderer,
        "native" => &NativeRenderer,
        "json" => &JsonRenderer,
        _ => {
            return Err(ComfortError::validation(
                "--format must be text, html, native or json",
            ))
        }
    };
    let output = renderer.render(&demo(format != "native")?, "kd_preview")?;
    if format == "html" || args.text("out")?.is_some() {
        return write(&args.output("dialog.html")?, output.as_bytes());
    }
    println!("{output}");
    Ok(())
}

pub(super) fn dialog_lint(_: &Args) -> ComfortResult<()> {
    for rich in [false, true] {
        let dialog = demo(rich)?;
        let issues = native_issues(&dialog);
        let name = if rich {
            "all components"
        } else {
            "native subset"
        };
        println!("{} ({name})", dialog.id());
        issues.iter().for_each(|i| println!("  {i}"));
        let errors = issues.iter().filter(|i| i.starts_with("error")).count();
        println!("  {errors} errors, {} notes", issues.len() - errors);
        // The check must agree with the renderer it speaks for.
        if NativeRenderer.render(&dialog, "lint").is_err() != (errors > 0) {
            return Err(ComfortError::internal("check and renderer disagree"));
        }
    }
    Ok(())
}

/// Lists what an account may do and which role or grant decides it.
pub(super) fn permission_explain(args: &Args) -> ComfortResult<()> {
    let mut permissions = Permissions::default();
    match args.file("in")? {
        Some(bytes) => {
            let data = serde_json::from_slice(&bytes)
                .map_err(|e| ComfortError::validation(format!("permission data: {e}")))?;
            permissions = Permissions::restore(data)?;
        }
        None => {
            RoleBuilder::new("helper")
                .allow("chat.*")
                .deny("chat.global")
                .define(&mut permissions)?;
            let role = RoleBuilder::new("moderator")
                .inherits("helper")
                .allow("moderation.*")
                .allow_in(&crate::base::WorldId::parse("REEF")?, "world.edit")
                .define(&mut permissions)?;
            permissions.assign_role(None, testing::account(1), &role, None, 0)?;
        }
    }
    let mut known = PermissionCatalog::default();
    for (id, about) in [
        ("chat.global", "Speak to everyone"),
        ("chat.staff", "Staff channel"),
        ("moderation.mute", "Silence players"),
        ("moderation.ban", "Ban accounts"),
        ("permission.manage", "Change rights"),
        ("world.edit", "Use the world editor"),
    ] {
        known.register(id, about)?;
    }
    let account = crate::base::AccountId::new(args.number("account", 1u64)?)
        .ok_or_else(|| ComfortError::validation("--account must be positive"))?;
    let scope = match args.text("world")? {
        Some(world) => Scope::World(crate::base::WorldId::parse(world)?),
        None => Scope::Global,
    };
    println!("{account} in {scope:?}");
    let now = crate::base::Clock::now_ms(&crate::base::SystemClock);
    for (permission, decision) in known.explain(&permissions, account, &scope, now) {
        let (mark, by) = match decision {
            Decision::Allowed { by } => ("yes", by),
            Decision::Denied { by: Some(by) } => ("no ", format!("denied by {by}")),
            Decision::Denied { by: None } => ("no ", "no grant".into()),
        };
        println!("  {mark} {permission:<20} {by}");
    }
    Ok(())
}

fn catalog(args: &Args) -> ComfortResult<ItemCatalog> {
    let Some(bytes) = args.file("in")? else {
        return Ok(testing::items());
    };
    ItemCatalog::from_json(&bytes).map_err(|issues| {
        issues.iter().for_each(|i| eprintln!("  {i}"));
        ComfortError::validation(format!("{} problems", issues.len()))
    })
}
pub(super) fn item_validate(args: &Args) -> ComfortResult<()> {
    let c = catalog(args)?;
    println!("{} items valid, version {:016x}", c.len(), c.version());
    Ok(())
}
pub(super) fn item_inspect(args: &Args) -> ComfortResult<()> {
    let c = catalog(args)?;
    let found = c.search(args.required("find")?);
    for item in found.iter().take(5) {
        println!(
            "{}",
            serde_json::to_string_pretty(item)
                .map_err(|e| ComfortError::internal(e.to_string()))?
        );
    }
    println!("{} matches", found.len());
    Ok(())
}
pub(super) fn config_check(args: &Args) -> ComfortResult<()> {
    let config = match args.file("in")? {
        Some(bytes) => KelpConfig::from_json(&bytes)?,
        None => KelpConfig::default(),
    };
    println!("{config:#?}\nvalid");
    Ok(())
}
pub(super) fn fixtures(args: &Args) -> ComfortResult<()> {
    let dir = args.output("fixtures")?;
    write(&dir.join("items.json"), &testing::items().to_json()?)?;
    write(&dir.join("config.json"), &KelpConfig::default().to_json()?)?;
    write(&dir.join("content.json"), &testing::content()?.to_json()?)
}

/// Checks a local copy of a signed Nemo release as the server would.
pub(super) fn nemo_verify(args: &Args) -> ComfortResult<()> {
    let need = |name| {
        args.text(name)?
            .ok_or_else(|| ComfortError::validation(format!("--{name} is required")))
    };
    let pin = crate::integrations::registry::ReleasePin::new(need("release")?, need("key")?)?;
    println!(
        "{}",
        crate::listener::nemo_release(need("in")?.as_ref(), &pin)?
    );
    Ok(())
}
