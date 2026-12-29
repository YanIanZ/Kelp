//! Complete starting points for common dialogs. They return a builder, so that
//! anything can be added before `build`.
use super::*;
use crate::base::page::Page;
use crate::text::RichText;

/// Message with one way out.
pub fn message(id: &str, title: &str, text: impl Into<RichText>) -> DialogBuilder {
    Dialog::new(id).title(title).text(text).close_button("OK")
}

/// Asks before doing something. Only `action` changes anything.
pub fn confirm(
    id: &str,
    title: &str,
    question: impl Into<RichText>,
    (action, label): (&str, &str),
) -> DialogBuilder {
    Dialog::new(id)
        .title(title)
        .text(question)
        .divider()
        .confirm_button(action, label)
        .back_button("Cancel")
}

/// Asks before something that cannot be undone. The player has to type `phrase`,
/// which the handler compares with [`phrase_matches`].
pub fn confirm_typed(
    id: &str,
    title: &str,
    warning: impl Into<RichText>,
    phrase: &str,
    (action, label): (&str, &str),
) -> DialogBuilder {
    Dialog::new(id)
        .title(title)
        .notice(NoticeKind::Warning, warning)
        .input("phrase", &format!("Type {phrase} to continue"))
        .confirm_button(action, label)
        .back_button("Cancel")
}
pub fn phrase_matches(values: &Values, phrase: &str) -> bool {
    values
        .text("phrase")
        .is_ok_and(|t| t.trim().eq_ignore_ascii_case(phrase))
}

/// One page of entries with a button each. Actions are `pick.KEY`.
pub fn picker<T>(
    id: &str,
    title: &str,
    page: &Page<T>,
    entry: impl Fn(&T) -> (String, RichText),
) -> DialogBuilder {
    Dialog::new(id)
        .title(title)
        .when(page.items.is_empty(), |d| d.text("Nothing here yet."))
        .each(&page.items, |d, item| {
            let (key, label) = entry(item);
            d.push_button(Button::new(
                &format!("pick.{key}"),
                label,
                ButtonKind::Action,
            ))
        })
        .when(page.pages > 1, |d| d.pager(page))
        .close_button("Close")
}
/// Key of the entry chosen in a [`picker`].
pub fn picked(action: &str) -> Option<&str> {
    action.strip_prefix("pick.")
}

/// Step of a form that spans several dialogs, numbered from one. Actions are
/// `step.next`, `step.done` on the last one, and going back.
pub fn step(
    id: &str,
    title: &str,
    (number, of): (u8, u8),
    body: impl FnOnce(DialogBuilder) -> DialogBuilder,
) -> DialogBuilder {
    let last = number >= of;
    let (action, label) = if last {
        ("step.done", "Finish")
    } else {
        ("step.next", "Continue")
    };
    Dialog::new(&format!("{id}.{number}"))
        .title(title)
        .subtitle(format!("Step {number} of {of}"))
        .include(body)
        .divider()
        .button(action, label)
        .back_button(if number > 1 { "Back" } else { "Cancel" })
}
