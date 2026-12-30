//! The dialog studio, where players choose the look of their dialogs.
use super::dialogs::Unsaved;
use super::dialogs::{field, Editor, Style, FIELDS};
use super::*;
use crate::base::SessionId;
use crate::dialogs::{
    render::{parse_response, NativeRenderer, Renderer},
    Dialog, DialogBuilder, DialogSessions, DialogTheme, Input, Next, NoticeKind, Outcome,
    Rejection, Submission,
};
use crate::logon;
use crate::text::{Rgba, RichText, TextColor, TextRules};

const TTL_MS: u64 = 120_000;
const SAVE_INTERVAL_MS: u64 = 3_000;
const INVALID: &str = "Check colors and use plain text without markup.";

/// Per-connection state. The server keeps the draft, the client only a token.
pub(super) struct Studio {
    sessions: DialogSessions<Style>,
    next_save: u64,
}

impl Default for Studio {
    fn default() -> Self {
        Self {
            sessions: DialogSessions::new(TTL_MS),
            next_save: 0,
        }
    }
}

enum Step {
    /// Not ours. Other handlers may claim the packet.
    Ignore,
    Reply(Arc<[u8]>),
    Save(Submission<Style>),
}

fn color(code: &str) -> ComfortResult<TextColor> {
    code.chars()
        .next()
        .and_then(TextColor::from_native_code)
        .ok_or_else(|| ComfortError::validation("unknown text code"))
}

fn themed(id: &str, title: &str, style: &Style) -> ComfortResult<DialogBuilder> {
    let [_, _, background, border, text, accent] = &style.0;
    Ok(Dialog::new(id)
        .title(RichText::default().colored(title, color(accent)?))
        .icon(ItemId::new(32).ok_or_else(|| ComfortError::internal("wrench item"))?)
        .theme(DialogTheme {
            background: Rgba::parse(background)?,
            border: Rgba::parse(border)?,
            text: color(text)?,
        }))
}

/// Uses the default theme, so it stays legible whatever colors are being edited.
fn edit(values: &[String; 6], error: Option<&str>) -> ComfortResult<Dialog> {
    themed("studio.edit", "Dialog studio", &Style::default())?
        .when(error.is_some(), |d| {
            d.notice(NoticeKind::Error, error.unwrap_or_default())
        })
        .text("Use RRGGBBAA hex. Text codes: w white, 2 green, 4 red, 6 gold, 9 yellow.")
        .each(
            FIELDS.iter().zip(values),
            |d, ((key, label, max), value)| {
                let rules = TextRules {
                    ascii: true,
                    ..TextRules::line(1, *max as u16)
                };
                d.field(Input::text(key, *label, rules).with_text(value))
            },
        )
        .button("preview", "Preview")
        .action_button("reset", "Preview defaults")
        .close_button("Cancel")
        .build()
}

fn preview(style: &Style) -> ComfortResult<Dialog> {
    themed("studio.preview", &style.0[0], style)?
        .text(style.0[1].as_str())
        .spacer()
        .action_button("save", "Save style")
        .action_button("edit", "Keep editing")
        .close_button("Cancel")
        .build()
}

fn panel(style: &Style) -> ComfortResult<Dialog> {
    themed("studio.panel", &style.0[0], style)?
        .text(style.0[1].as_str())
        .close_button("Close")
        .build()
}

fn wire(dialog: &Dialog, token: &str) -> ComfortResult<Arc<[u8]>> {
    Ok(logon::dialog(&NativeRenderer.render(dialog, token)?).into())
}

impl Studio {
    fn current(&self, session: SessionId) -> ComfortResult<Arc<[u8]>> {
        match self.sessions.current(session) {
            Some((dialog, token)) => wire(dialog, token),
            None => Ok(Arc::from([])),
        }
    }

    fn step(
        &mut self,
        style: &Style,
        session: SessionId,
        text: &str,
        now: u64,
    ) -> ComfortResult<Step> {
        match (field(text, "action"), field(text, "text")) {
            (Some("input"), Some("/dialogs")) => {
                self.sessions
                    .open(session, edit(&style.0, None)?, style.clone(), now);
                return self.current(session).map(Step::Reply);
            }
            (Some("input"), Some("/panel")) => {
                return wire(&panel(style)?, "kelp_panel").map(Step::Reply)
            }
            (Some("dialog_return"), _) => {}
            _ => return Ok(Step::Ignore),
        }
        // Store dialogs answer with the same action, so ownership comes first.
        let name = field(text, "dialog_name");
        if !self
            .sessions
            .current(session)
            .is_some_and(|(_, token)| Some(token) == name)
        {
            return Ok(Step::Ignore);
        }
        let Ok(mut response) = parse_response(text) else {
            // A separator typed into a field makes the whole packet ambiguous.
            self.sessions
                .open(session, edit(&style.0, Some(INVALID))?, style.clone(), now);
            return self.current(session).map(Step::Reply);
        };
        // Clients may add fields of their own. Only known inputs are read.
        response
            .fields
            .retain(|key, _| FIELDS.iter().any(|(known, _, _)| key == known));
        let submission = match self.sessions.respond(session, &response, now, |_| false) {
            Ok(Outcome::Submitted(submission)) => submission,
            Err(Rejection::Expired) => {
                return Ok(Step::Reply(
                    logon::console("Editor expired. Type /dialogs.").into(),
                ))
            }
            // Either annotated and still open, or closed after too many attempts.
            Err(Rejection::Invalid(_)) => return self.current(session).map(Step::Reply),
            Ok(_) | Err(_) => return Ok(Step::Reply(Arc::from([]))),
        };
        let draft = (*submission.state).clone();
        let next = match submission.action.as_str() {
            "preview" => {
                let mut values = draft.0.clone();
                for (value, (key, _, _)) in values.iter_mut().zip(FIELDS) {
                    *value = submission.values.text(key)?.to_owned();
                }
                match Style::decode(&values.join("|")) {
                    Some(style) => Next::Replace(preview(&style)?, style),
                    // Keeps what was typed, so one bad color costs one correction.
                    None => Next::Replace(edit(&values, Some(INVALID))?, draft),
                }
            }
            "reset" => Next::Replace(preview(&Style::default())?, Style::default()),
            "edit" => Next::Replace(edit(&draft.0, None)?, draft),
            "save" if now < self.next_save => {
                let wait = ComfortError::rate_limited("Please wait before saving another style.");
                self.sessions.fail(&submission, &wait, now)?;
                return self.current(session).map(Step::Reply);
            }
            "save" => {
                self.next_save = now.saturating_add(SAVE_INTERVAL_MS);
                return Ok(Step::Save(submission));
            }
            _ => Next::Close,
        };
        self.sessions.finish(&submission, next, now)?;
        self.current(session).map(Step::Reply)
    }

    pub(super) fn saved(
        &mut self,
        submission: &Form,
        stored: bool,
        now: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        if stored {
            self.sessions.finish(submission, Next::Close, now)?;
            return Ok(logon::console("Style saved. Type /panel to view it.").into());
        }
        let error = ComfortError::storage("dialog style");
        self.sessions.fail(submission, &error, now)?;
        self.current(submission.session)
    }
}

/// A submitted form that waits for the store.
pub(super) type Form = Submission<Style>;

impl Editor {
    /// Answers `/dialogs`, `/panel` and forms of the studio. Nothing for other text.
    /// `now` is in milliseconds.
    pub(super) fn handle(
        &mut self,
        session: SessionId,
        text: &str,
        now: u64,
    ) -> ComfortResult<Option<Arc<[u8]>>> {
        Ok(match self.studio.step(&self.style, session, text, now)? {
            Step::Ignore => None,
            Step::Reply(reply) => Some(reply),
            Step::Save(submission) => {
                let style = (*submission.state).clone();
                self.unsaved = Some(Unsaved {
                    style,
                    form: submission,
                });
                Some(Arc::from([]))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CORAL: &str = "Coral Bay|Hello Kelp!|102030FF|00FFCCFF|o|5";
    const FORM: &str =
        "title|Coral Bay\nbody|Hello Kelp!\nbg|102030FF\nedge|00FFCCFF\ntextcolor|o\naccent|5";

    struct Client(Studio, Style, SessionId);
    impl Client {
        fn new() -> Self {
            let id = SessionId::new(7).unwrap();
            Self(Studio::default(), Style::default(), id)
        }
        fn send(&mut self, text: &str, now: u64) -> Step {
            self.0.step(&self.1, self.2, text, now).unwrap()
        }
        fn token(&self) -> String {
            self.0.sessions.current(self.2).unwrap().1.to_owned()
        }
        fn answer(&mut self, button: &str, fields: &str, now: u64) -> Step {
            let text = format!(
                "action|dialog_return\ndialog_name|{}\nbuttonClicked|{button}\n{fields}",
                self.token()
            );
            self.send(&text, now)
        }
        fn dialog(&self) -> &Dialog {
            self.0.sessions.current(self.2).unwrap().0
        }
    }
    fn shows(step: Step, expected: &str) {
        let Step::Reply(bytes) = step else {
            panic!("expected a reply")
        };
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains(expected), "{expected:?} not in {text:?}");
    }

    /// The output of the editor that was removed at this point, byte for byte. Change
    /// the numbers only together with a check on a stock client.
    #[test]
    fn output_is_what_clients_have_been_shown() {
        // The default of that time. The numbers are about the markup, not the colors.
        let cove = "Kelp Cove|Welcome to my world!|10354AEB|54E7CBFF|w|2";
        let styles = [cove, CORAL].map(|raw| Style::decode(raw).unwrap());
        let sums = styles.map(|style| {
            // The editor has the default colors, so only those may differ from then.
            let edit = wire(&edit(&style.0, None).unwrap(), "kd_1").unwrap();
            let mut edit = edit.to_vec();
            for (now, then) in [
                ("18,58,42,240", "16,53,74,235"),
                ("79,168,108,255", "84,231,203,255"),
                ("`wDialog studio", "`2Dialog studio"),
            ] {
                let at = edit.windows(now.len()).position(|w| w == now.as_bytes());
                let at = at.unwrap_or_else(|| panic!("{now} is missing"));
                edit[at..at + now.len()].copy_from_slice(then.as_bytes());
            }
            let edit = Arc::from(edit);
            let preview = wire(&preview(&style).unwrap(), "kd_1").unwrap();
            let panel = wire(&panel(&style).unwrap(), "kelp_panel").unwrap();
            assert_eq!(panel, style.panel(&style.0[0], &style.0[1], 32));
            [edit, preview, panel].map(|b| crate::base::num::fnv1a(&b))
        });
        assert_eq!(
            sums,
            [
                [
                    8222084645341288786,
                    7425949449151593295,
                    9707414937875636064
                ],
                [
                    7695065057530881245,
                    5645729382805317152,
                    2154239881048815125
                ],
            ]
        );
    }

    #[test]
    fn edits_previews_and_saves_once() {
        let mut c = Client::new();
        shows(c.send("action|input\n|text|/dialogs", 0), "Dialog studio");
        // Fields added by the client itself do not block the form.
        shows(
            c.answer("preview", &format!("{FORM}\nextra|1"), 1),
            "Coral Bay",
        );
        shows(c.answer("edit", "", 2), "add_text_input|title");
        shows(c.answer("preview", FORM, 3), "Save style");
        let token = c.token();
        let Step::Save(submission) = c.answer("save", "", 4) else {
            panic!("expected a save")
        };
        assert_eq!(*submission.state, Style::decode(CORAL).unwrap());
        // A second click while the first is being stored must not save again.
        let again = format!("action|dialog_return\ndialog_name|{token}\nbuttonClicked|save");
        assert!(matches!(c.send(&again, 4), Step::Ignore));
        c.0.saved(&submission, true, 5).unwrap();
        assert!(matches!(c.send(&again, 6), Step::Ignore));
    }

    #[test]
    fn rejected_input_stays_open_and_keeps_text() {
        let mut c = Client::new();
        c.send("action|input\n|text|/dialogs", 0);
        let bad = FORM.replace("102030FF", "nothex");
        shows(c.answer("preview", &bad, 1), INVALID);
        assert!(c.dialog().inputs().any(|i| matches!(&i.kind,
            crate::dialogs::InputKind::Text { value, .. } if value == "Coral Bay")));
        let long = FORM.replace("Coral Bay", &"x".repeat(29));
        shows(c.answer("preview", &long, 2), "at most 28");
        shows(
            c.answer("preview", &FORM.replace("Coral Bay", "a|b"), 3),
            INVALID,
        );
        let markup = FORM.replace("Coral Bay", "\u{60}4spoof");
        shows(c.answer("preview", &markup, 4), INVALID);
    }

    #[test]
    fn failures_and_limits_leave_the_preview_open() {
        let mut c = Client::new();
        c.send("action|input\n|text|/dialogs", 0);
        c.answer("reset", "", 1);
        let Step::Save(submission) = c.answer("save", "", 2) else {
            panic!("expected a save")
        };
        shows(
            Step::Reply(c.0.saved(&submission, false, 3).unwrap()),
            "Nothing was changed",
        );
        shows(c.answer("save", "", 4), "Please wait");
        assert!(matches!(
            c.answer("save", "", 2 + SAVE_INTERVAL_MS),
            Step::Save(_)
        ));
    }

    #[test]
    fn other_dialogs_pass_through_and_old_ones_expire() {
        let mut c = Client::new();
        for text in [
            "action|input\n|text|hello",
            "action|dialog_return\ndialog_name|kelp_store\nbuttonClicked|buy",
        ] {
            assert!(matches!(c.send(text, 0), Step::Ignore));
        }
        c.send("action|input\n|text|/dialogs", 0);
        shows(c.answer("preview", FORM, TTL_MS), "Editor expired");
    }
}
