//! Multiple choices, conditions between inputs, templates and native checks.
use kelp_server::base::{page::paginate, *};
use kelp_server::dialogs::{render::*, templates, *};
use kelp_server::text::TextRules;

fn me() -> SessionId {
    SessionId::new(1).unwrap()
}
/// Shows a dialog, answers it once and returns what came of it.
fn submit(dialog: &Dialog, fields: &[(&str, &str)]) -> Result<Values, FieldErrors> {
    let mut s = DialogSessions::new(60_000);
    s.open(me(), dialog.clone(), (), 0);
    let response = DialogResponse {
        token: s.current(me()).unwrap().1.into(),
        action: Some("ok".into()),
        fields: fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    };
    match s.respond(me(), &response, 1, |_| true) {
        Ok(Outcome::Submitted(s)) => Ok(s.values),
        Err(Rejection::Invalid(errors)) => Err(errors),
        other => panic!("{:?}", other.map(|_| ())),
    }
}
fn error(dialog: &Dialog, fields: &[(&str, &str)]) -> (String, String) {
    submit(dialog, fields).unwrap_err().pop_first().unwrap()
}
fn form() -> DialogBuilder {
    Dialog::new("form").title("Form").button("ok", "OK")
}
fn optional(name: &str) -> Input {
    Input::text(name, name, TextRules::line(0, 20))
}

#[test]
fn multiple_choices_accept_only_offered_keys() {
    let options = || {
        let mut o: Vec<_> = ["red", "green", "blue", "gold"]
            .map(|c| Choice::new(c, c))
            .into();
        o[3].enabled = false;
        o
    };
    let d = form()
        .multi_choice("colors", "Colors", options(), &["red"], (1, 2))
        .build()
        .unwrap();
    let chosen = submit(&d, &[("colors", "green,blue")]).unwrap();
    let keys: Vec<_> = chosen.choices("colors").unwrap().iter().collect();
    assert_eq!(keys, ["blue", "green"]);
    assert!(chosen.choice("colors").is_err(), "kinds are not mixed up");
    for bad in [
        "",
        "red,green,blue",
        "gold",
        "pink",
        "red,red",
        "red, green",
    ] {
        assert_eq!(error(&d, &[("colors", bad)]).0, "colors", "{bad}");
    }
    assert!(submit(&d, &[]).is_err());
    assert_eq!(d.inputs().next().unwrap().summary(), "red");
    let text = TextRenderer.render(&d, "t").unwrap();
    assert!(text.contains("(choose 1 to 2): [x] red  [ ] green"));
    let html = HtmlRenderer.render(&d, "t").unwrap();
    assert_eq!(html.matches("type=\"checkbox\"").count(), 4);
    assert!(NativeRenderer.render(&d, "t").is_err());

    let build = |options, selected: &[&str], count| {
        form()
            .multi_choice("c", "C", options, selected, count)
            .build()
    };
    assert!(build(options(), &[], (0, 4)).is_ok());
    assert!(build(options(), &["pink"], (0, 4)).is_err());
    assert!(build(options(), &["red", "blue"], (0, 1)).is_err());
    assert!(build(options(), &[], (2, 1)).is_err());
    assert!(build(options(), &[], (0, 0)).is_err());
    assert!(build(options(), &[], (4, 4)).is_err(), "only 3 are enabled");
    assert!(build(vec![Choice::new("a,b", "A")], &[], (0, 1)).is_err());
    assert!(build(vec![], &[], (0, 1)).is_err());
}

#[test]
fn rules_compare_inputs_after_each_is_valid() {
    let d = form()
        .password("new", "New")
        .password("again", "Again")
        .number("price", "Price", 5, 0, 100)
        .number("budget", "Budget", 10, 0, 100)
        .toggle("gift", "Gift", false)
        .field(optional("note"))
        .rule(Rule::same_as("again", "new"))
        .rule(Rule::at_most("price", "budget"))
        .rule(Rule::sum_at_most(&["price", "budget"], 150))
        .rule(Rule::required_when("note", "gift"))
        .build()
        .unwrap();
    let with = |changes: &[(&'static str, &'static str)]| {
        let mut fields = vec![
            ("new", "pw"),
            ("again", "pw"),
            ("price", "5"),
            ("budget", "10"),
            ("gift", "0"),
            ("note", ""),
        ];
        for (k, v) in changes {
            fields.iter_mut().find(|f| f.0 == *k).unwrap().1 = v;
        }
        fields
    };
    assert!(submit(&d, &with(&[])).is_ok());
    assert!(submit(&d, &with(&[("gift", "1"), ("note", "Hi")])).is_ok());
    let fails = |changes: &[(&'static str, &'static str)]| error(&d, &with(changes));
    assert_eq!(
        fails(&[("again", "pq")]),
        ("again".into(), "does not match".into())
    );
    assert_eq!(
        fails(&[("price", "11")]),
        ("price".into(), "must be at most 10".into())
    );
    assert_eq!(fails(&[("price", "90"), ("budget", "90")]).0, "price");
    assert_eq!(fails(&[("gift", "1")]).0, "note");
    assert_eq!(fails(&[("gift", "1"), ("note", "   ")]).0, "note");
    // A malformed value is reported alone, without a misleading rule message.
    let errors = submit(&d, &with(&[("price", "x"), ("again", "pq")])).unwrap_err();
    assert_eq!(errors.keys().collect::<Vec<_>>(), ["price"]);

    let d = form()
        .field(optional("a"))
        .field(optional("b"))
        .rule(Rule::differs_from("a", "b"))
        .build()
        .unwrap();
    assert!(submit(&d, &[("a", "x"), ("b", "y")]).is_ok());
    assert_eq!(error(&d, &[("a", "x"), ("b", "x")]).0, "a");
}

#[test]
fn rules_that_could_not_be_enforced_do_not_build() {
    let base = || {
        form()
            .field(optional("text"))
            .number("n", "N", 1, 0, 9)
            .toggle("t", "T", false)
    };
    for rule in [
        Rule::same_as("text", "missing"),
        Rule::same_as("text", "n"),
        Rule::same_as("text", "text"),
        Rule::at_most("n", "text"),
        Rule::sum_at_most(&[], 5),
        Rule::sum_at_most(&["n", "t"], 5),
        Rule::required_when("n", "t"),
        Rule::required_when("text", "n"),
        Rule::differs_from("n", "n"),
    ] {
        assert!(base().rule(rule.clone()).build().is_err(), "{rule:?}");
    }
    let many = (0..33).fold(base(), |d, _| d.rule(Rule::sum_at_most(&["n"], 5)));
    assert!(many.build().is_err());

    // Rules written inside a layout are not lost.
    let nested = form()
        .section("Limits", |s| {
            s.row(|r| {
                r.number("low", "Low", 1, 0, 9)
                    .number("high", "High", 2, 0, 9)
                    .rule(Rule::at_most("low", "high"))
            })
        })
        .build()
        .unwrap();
    assert_eq!(error(&nested, &[("low", "5"), ("high", "2")]).0, "low");

    // Rules follow the active tab, and cannot reach into a hidden one.
    fn first(d: DialogBuilder) -> DialogBuilder {
        d.number("a", "A", 1, 0, 9)
            .rule(Rule::sum_at_most(&["a"], 5))
    }
    fn second(d: DialogBuilder) -> DialogBuilder {
        d.number("b", "B", 1, 0, 9)
            .rule(Rule::sum_at_most(&["b"], 3))
    }
    let tabs = |active: &str| form().tabs(active, &[("one", "One", first), ("two", "Two", second)]);
    assert!(submit(&tabs("one").build().unwrap(), &[("a", "5")]).is_ok());
    assert!(submit(&tabs("two").build().unwrap(), &[("b", "5")]).is_err());
    let hidden = tabs("one").rule(Rule::sum_at_most(&["b"], 3)).build();
    assert!(hidden.is_err());
}

#[test]
fn templates_build_and_work_natively() {
    let page = paginate(&[1, 2, 3, 4, 5], 1, 2);
    let entry = |n: &i32| (format!("w{n}"), format!("World {n}").into());
    let all = [
        templates::message("m", "Hello", "Text"),
        templates::confirm("c", "Sell?", "Sell 5 Rock?", ("sell", "Sell")),
        templates::confirm_typed("x", "Reset", "Gone forever.", "RESET", ("reset", "Reset")),
        templates::picker("p", "Worlds", &page, entry),
        templates::picker("p", "Worlds", &paginate(&[], 0, 5), entry),
        templates::step("setup", "Setup", (1, 2), |d| d.input("name", "Name")),
        templates::step("setup", "Setup", (2, 2), |d| {
            d.details([("Name", "Reef"), ("Size", "100x60")])
        }),
    ];
    let dialogs: Vec<_> = all.into_iter().map(|d| d.build().unwrap()).collect();
    for d in &dialogs {
        NativeRenderer.render(d, "t").unwrap();
        let errors = native_issues(d);
        assert!(errors.iter().all(|e| e.starts_with("note")), "{errors:?}");
    }
    let actions =
        |i: usize| -> Vec<_> { dialogs[i].buttons().map(|b| b.action.as_str()).collect() };
    assert_eq!(
        actions(3),
        ["pick.w3", "pick.w4", "page.previous", "page.next", "close"]
    );
    assert_eq!(templates::picked("pick.w3"), Some("w3"));
    assert_eq!(templates::picked("close"), None);
    assert_eq!(actions(4), ["close"]);
    assert_eq!((actions(5)[0], actions(6)[0]), ("step.next", "step.done"));
    let d = Dialog::new("d")
        .title("D")
        .input("phrase", "P")
        .button("ok", "OK")
        .build()
        .unwrap();
    let typed = |t| submit(&d, &[("phrase", t)]).unwrap();
    assert!(templates::phrase_matches(&typed("reset "), "RESET"));
    assert!(!templates::phrase_matches(&typed("reset!"), "RESET"));
}

#[test]
fn native_check_agrees_with_the_renderer() {
    let choice = vec![Choice::new("a", "A")];
    let samples = [
        form().image("reef/shell", "Shell"),
        form().toggle("t", "T", true),
        form().multiline("m", "M", 50),
        form().password("p", "P"),
        form().choice("c", "C", ChoiceStyle::Radio, choice.clone(), None),
        form().multi_choice("c", "C", choice, &[], (0, 1)),
        form().input("name", "Name").number("n", "N", 1, 0, 5),
        form().slider("s", "S", 1, (0, 5), 1),
        form().text("x").tooltip("tip").progress("P", 1, 2),
        form().grid(2, |g| g.text("a").text("b")),
    ];
    for sample in samples {
        let d = sample.build().unwrap();
        let issues = native_issues(&d);
        assert_eq!(
            NativeRenderer.render(&d, "t").is_err(),
            issues.iter().any(|i| i.starts_with("error")),
            "{issues:?}"
        );
    }
    // Every problem is listed at once, hidden tabs included.
    fn bad(d: DialogBuilder) -> DialogBuilder {
        d.toggle("t", "T", true).image("a", "A")
    }
    let d = form()
        .tabs("x", &[("x", "X", |d| d.text("ok")), ("y", "Y", bad)])
        .build()
        .unwrap();
    assert_eq!(native_issues(&d).len(), 2);
}
