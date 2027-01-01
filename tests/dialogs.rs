use kelp_server::base::{page::paginate, *};
use kelp_server::dialogs::render::*;
use kelp_server::dialogs::*;
use kelp_server::text::{RichText, TextColor};

fn session(n: u64) -> SessionId {
    SessionId::new(n).unwrap()
}
fn answer(token: &str, action: &str, fields: &[(&str, &str)]) -> DialogResponse {
    DialogResponse {
        token: token.into(),
        action: Some(action.into()),
        fields: fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}
fn quote() -> Dialog {
    Dialog::new("quote")
        .title("Quote")
        .number("count", "Count", 1, 1, 10)
        .password("pin", "PIN")
        .button("buy", "Buy")
        .push_button(
            Button::new("refund", "Refund", ButtonKind::Action)
                .requires(PermissionId::parse("shop.refund").unwrap()),
        )
        .push_button(Button::new("sold_out", "Rare", ButtonKind::Submit).enabled(false))
        .navigate_button(DialogId::parse("help").unwrap(), "Help")
        .close_button("Close")
        .build()
        .unwrap()
}
fn token<S>(s: &DialogSessions<S>, n: u64) -> String {
    s.current(session(n)).unwrap().1.to_owned()
}
const GOOD: [(&str, &str); 2] = [("count", "3"), ("pin", "1234")];

#[test]
fn every_component_renders_headless_and_html() {
    let choices = || {
        vec![
            Choice::new("a", "Alpha"),
            Choice {
                enabled: false,
                ..Choice::new("b", "Beta")
            },
        ]
    };
    let page = paginate(&[1, 2, 3], 1, 1);
    let dialog = Dialog::new("gallery")
        .title(RichText::new("Kelp ").colored("Gallery", TextColor::Gold))
        .header("Header")
        .subtitle("Subtitle")
        .notice(NoticeKind::Warning, "Careful")
        .divider()
        .spacer()
        .image("reef/shell", "A shell")
        .item(ItemId::new(2).unwrap(), 5, "Dirt")
        .progress("Tide", 3, 4)
        .list(["one", "two"])
        .table(["Name", "Qty"], vec![vec!["Rock".into(), "12".into()]])
        .toggle("t", "Toggle", true)
        .slider("s", "Slider", 5, (0, 10), 5)
        .search("q", "sh")
        .multiline("m", "Notes", 200)
        .choice("c", "Pick", ChoiceStyle::Dropdown, choices(), Some("a"))
        .grid(2, |g| g.text("1").text("2").text("3"))
        .tabs(
            "two",
            &[
                ("one", "One", |b| b.text("hidden")),
                ("two", "Two", |b| b.text("shown")),
            ],
        )
        .pager(&page)
        .section("Danger", |s| {
            s.confirm_button("wipe", "Wipe").tooltip("No undo")
        })
        .when(false, |d| d.text("absent"))
        .build()
        .unwrap();
    let text = TextRenderer.render(&dialog, "t").unwrap();
    for expected in [
        "== Kelp Gallery ==",
        "Tide [###############.....] 3/4",
        "Name | Qty",
        "[x] Toggle",
        "Pick: (x) Alpha  ( ) Beta (disabled)",
        "1  2\n3",
        "<One | *Two*>",
        "  shown",
        "[Previous]  Page 2 of 3  [Next]",
        "  [!Wipe]",
        "(? No undo)",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in\n{text}");
    }
    assert!(!text.contains("hidden") && !text.contains("absent"));
    let html = HtmlRenderer.render(&dialog, "t").unwrap();
    assert!(html.contains("<progress value=\"3\" max=\"4\">") && !html.contains("<script"));
    assert!(JsonRenderer
        .render(&dialog, "t")
        .unwrap()
        .contains("\"table\""));
    // Explicit error instead of a dialog that is missing an image.
    let error = NativeRenderer.render(&dialog, "t").unwrap_err();
    assert!(error.message().contains("does not support images"));
}

#[test]
fn builder_rejects_broken_definitions() {
    let base = || Dialog::new("x").title("X");
    let bad = [
        Dialog::new("x"),
        Dialog::new("X y").title("X"),
        base().input("a", "A").input("a", "A"),
        base().button("a", "A").action_button("a", "A"),
        base().input("dialog_name", "A"),
        base().button("a|b", "A"),
        base().number("n", "N", 11, 0, 10),
        base().slider("n", "N", 3, (0, 10), 5),
        base().progress("p", 0, 0),
        base().table(["a", "b"], vec![vec!["x".into()]]),
        base().choice("c", "C", ChoiceStyle::Radio, vec![], None),
        base().tabs("z", &[("a", "A", |b| b)]),
        base().tabs(
            "a",
            &[
                ("a", "A", |b| b),
                ("b", "B", |b| b.number("n", "N", 9, 0, 1)),
            ],
        ),
        base().grid(0, |g| g),
        base().each(0..300, |d, _| d.spacer()),
        base().row(|r| r.row(|r| r.row(|r| r.row(|r| r.row(|r| r.row(|r| r.spacer())))))),
    ];
    for (i, builder) in bad.into_iter().enumerate() {
        assert!(builder.build().is_err(), "case {i}");
    }
}

#[test]
fn answers_are_bound_validated_and_single_use() {
    let mut s = DialogSessions::new(1000);
    s.open(session(1), quote(), 250u64, 0);
    s.open(session(2), quote(), 999, 0);
    let (t1, t2) = (token(&s, 1), token(&s, 2));
    let none = |_: &PermissionId| false;
    let mut respond = |n, r: &DialogResponse, now| s.respond(session(n), r, now, none);
    // Another player's token, unknown and disabled actions, missing permission.
    assert_eq!(
        respond(1, &answer(&t2, "buy", &GOOD), 0).unwrap_err(),
        Rejection::Stale
    );
    for action in ["steal", "sold_out", "tab.x"] {
        assert_eq!(
            respond(1, &answer(&t1, action, &GOOD), 0).unwrap_err(),
            Rejection::UnknownAction
        );
    }
    assert_eq!(
        respond(1, &answer(&t1, "refund", &[]), 0).unwrap_err(),
        Rejection::Forbidden
    );
    // Bad and smuggled fields leave the dialog open.
    let forged = [("count", "11"), ("pin", "1"), ("price", "0")];
    let Err(Rejection::Invalid(errors)) = respond(1, &answer(&t1, "buy", &forged), 0) else {
        panic!()
    };
    assert_eq!(errors.keys().collect::<Vec<_>>(), ["count", "price"]);
    let ok = answer(&t1, "buy", &GOOD);
    let Ok(Outcome::Submitted(sub)) = respond(1, &ok, 0) else {
        panic!()
    };
    assert_eq!((sub.values.number("count").unwrap(), *sub.state), (3, 250));
    assert!(
        !format!("{sub:?} {ok:?}").contains("1234"),
        "PIN leaked to debug output"
    );
    assert!(sub.values.text("count").is_err());
    // Duplicate while the first is in progress, and replay after it finished.
    assert_eq!(respond(1, &ok, 0).unwrap_err(), Rejection::Stale);
    assert_eq!(
        respond(2, &answer(&t2, "buy", &GOOD), 1000).unwrap_err(),
        Rejection::Expired
    );
    s.finish(&sub, Next::Stay, 0).unwrap();
    assert_ne!(token(&s, 1), t1);
    assert_eq!(
        s.respond(session(1), &ok, 0, none).unwrap_err(),
        Rejection::Stale
    );
    assert!(
        s.finish(&sub, Next::Close, 0).is_err(),
        "completion is single use"
    );
    assert!(s.current(session(2)).is_none());
}

#[test]
fn lifecycle_history_disconnect_and_expiry() {
    let mut s = DialogSessions::new(1000);
    let any = |_: &PermissionId| true;
    s.open(session(1), quote(), (), 0);
    let t = token(&s, 1);
    let nav = s
        .respond(session(1), &answer(&t, "go.help", &[]), 0, any)
        .unwrap();
    assert!(matches!(nav, Outcome::Navigate(ref id, _) if id.as_str() == "help"));
    let help = Dialog::new("help")
        .title("Help")
        .back_button("Back")
        .build()
        .unwrap();
    s.push(session(1), help, (), 0).unwrap();
    let back = answer(&token(&s, 1), "back", &[]);
    assert!(matches!(
        s.respond(session(1), &back, 0, any),
        Ok(Outcome::Returned)
    ));
    assert_eq!(s.current(session(1)).unwrap().0.id().as_str(), "quote");
    assert_ne!(token(&s, 1), t, "returning issues a new token");
    // Disconnect while an action is still running.
    let buy = answer(&token(&s, 1), "buy", &GOOD);
    let Ok(Outcome::Submitted(sub)) = s.respond(session(1), &buy, 0, any) else {
        panic!()
    };
    assert!(
        s.expire(5000).is_empty(),
        "work in progress does not expire"
    );
    s.close(session(1));
    assert!(s.finish(&sub, Next::Stay, 0).is_err());
    s.open(session(3), quote(), (), 0);
    assert_eq!((s.expire(999), s.expire(1000)), (vec![], vec![session(3)]));
    s.open(session(1), quote(), (), 0);
    for _ in 0..7 {
        s.push(session(1), quote(), (), 0).unwrap();
    }
    assert!(s.push(session(1), quote(), (), 0).is_err());
}

#[test]
fn router_dispatches_and_recovers_from_errors() {
    #[derive(Default)]
    struct Shop {
        sold: i64,
    }
    let mut registry = DialogRegistry::default();
    registry.register("quote", |_: &Shop| Ok(quote())).unwrap();
    assert!(
        registry.check(&Shop::default()).is_err(),
        "help is not registered yet"
    );
    let help = |s: &Shop| {
        Dialog::new("help")
            .title(format!("Sold {}", s.sold))
            .back_button("Back")
            .build()
    };
    registry.register("help", help).unwrap();
    registry.check(&Shop::default()).unwrap();
    let mut router = DialogRouter::default();
    router
        .on("quote", "buy", |shop: &mut Shop, s: &Submission<u8>| {
            let n = s.values.number("count")?;
            if n > 5 {
                return Err(ComfortError::limit_exceeded("Only 5 in stock."));
            }
            shop.sold += n;
            Ok(Next::Stay)
        })
        .unwrap();
    let mut s = DialogSessions::new(1000);
    let mut shop = Shop::default();
    s.open(session(1), quote(), 0, 0);
    let mut go = |action: &str, fields: &[(&str, &str)]| {
        let r = answer(&token(&s, 1), action, fields);
        router
            .dispatch(&mut s, &registry, &mut shop, session(1), &r, 0, |_| true)
            .unwrap();
        TextRenderer
            .render(s.current(session(1)).unwrap().0, "")
            .unwrap()
    };
    for _ in 0..2 {
        let shown = go("buy", &[("count", "9"), ("pin", "1")]);
        assert_eq!(shown.matches("(Error) Only 5 in stock.").count(), 1);
    }
    go("buy", &GOOD);
    assert!(go("go.help", &[]).contains("== Sold 3 =="));
    go("back", &[]);
    assert!(go("refund", &[]).contains("(Error) This action is not available."));
    assert_eq!(shop.sold, 3);
}

#[test]
fn native_round_trip_cannot_be_injected() {
    let d = Dialog::new("n")
        .title("`4Admin|x\nend_dialog|evil|")
        .field(
            Input::text("name", "Name", kelp_server::text::TextRules::line(0, 20))
                .with_text("a|b`"),
        )
        .button("ok", "OK")
        .close_button("Leave")
        .build()
        .unwrap();
    let out = NativeRenderer.render(&d, "kd_1").unwrap();
    assert_eq!(
        out.lines()
            .filter(|l| l.starts_with("end_dialog|"))
            .collect::<Vec<_>>(),
        ["end_dialog|kd_1|Leave||"]
    );
    assert!(out.contains("add_text_input|name|Name|a/b'|20|\nadd_button|ok|OK|noflags|0|0|"));
    let r =
        parse_response("action|dialog_return\ndialog_name|kd_1|\nbuttonClicked|ok\n").unwrap_err();
    assert!(r.message().contains("ambiguous"));
    let r =
        parse_response("action|dialog_return\ndialog_name|kd_1\nbuttonClicked|ok\n\nname|Kai\n")
            .unwrap();
    assert_eq!(
        (
            r.token.as_str(),
            r.action.as_deref(),
            r.fields["name"].as_str()
        ),
        ("kd_1", Some("ok"), "Kai")
    );
    assert!(parse_response("action|dialog_return\ndialog_name|a\ndialog_name|b").is_err());
    assert!(parse_response("action|input\ntext|hi").is_err());
}

#[test]
fn only_the_button_of_the_client_works_without_a_name() {
    let form = |button: Button| {
        let d = Dialog::new("sign").title("Sign").push_button(button);
        d.close_button("Cancel").build().unwrap()
    };
    let save = || Button::new("write", "OK", ButtonKind::Submit);
    let unnamed = |token: &str| DialogResponse {
        token: token.into(),
        action: None,
        fields: Default::default(),
    };
    let mut open = DialogSessions::<()>::new(1000);
    open.open(session(1), form(save().by_default()), (), 0);
    let shown = NativeRenderer
        .render(open.current(session(1)).unwrap().0, "t")
        .unwrap();
    assert!(shown.ends_with("end_dialog|t|Cancel|OK|") && !shown.contains("add_button"));
    let at = token(&open, 1);
    let sent = open.respond(session(1), &unnamed(&at), 1, |_| true);
    assert!(matches!(sent, Ok(Outcome::Submitted(s)) if s.action == "write"));
    // Everywhere else such an answer closes the dialog, and never agrees to anything.
    open.open(session(2), form(save()), (), 0);
    let at = token(&open, 2);
    let sent = open.respond(session(2), &unnamed(&at), 1, |_| true);
    assert!(matches!(sent, Ok(Outcome::Closed)));
}
