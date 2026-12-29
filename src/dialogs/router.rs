use super::response::DialogResponse;
pub use super::session::Next;
use super::{
    Component, Dialog, DialogRegistry, DialogSessions, NoticeKind, Outcome, Rejection, Submission,
};
use crate::base::{ComfortError, ComfortResult, DialogId, PermissionId, SessionId};
use std::collections::BTreeMap;

type Handler<C, S> = Box<dyn Fn(&mut C, &Submission<S>) -> ComfortResult<Next<S>> + Send + Sync>;

/// Dispatches accepted answers to synchronous handlers. For asynchronous work,
/// use [`DialogSessions::respond`] and [`DialogSessions::finish`] directly.
pub struct DialogRouter<C, S> {
    handlers: BTreeMap<(DialogId, String), Handler<C, S>>,
}

impl<C, S> Default for DialogRouter<C, S> {
    fn default() -> Self {
        Self {
            handlers: BTreeMap::new(),
        }
    }
}

impl<C, S: Clone> DialogRouter<C, S> {
    pub fn on(
        &mut self,
        dialog: &str,
        action: &str,
        handler: impl Fn(&mut C, &Submission<S>) -> ComfortResult<Next<S>> + Send + Sync + 'static,
    ) -> ComfortResult<()> {
        let key = (DialogId::parse(dialog)?, action.to_owned());
        if self.handlers.contains_key(&key) {
            return Err(ComfortError::conflict(format!(
                "duplicate handler {dialog}/{action}"
            )));
        }
        self.handlers.insert(key, Box::new(handler));
        Ok(())
    }

    /// Handles one answer completely. Afterwards, render
    /// [`DialogSessions::current`] if there is one. A failing handler leaves its
    /// dialog open with the error message shown on top.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch(
        &self,
        sessions: &mut DialogSessions<S>,
        registry: &DialogRegistry<C>,
        context: &mut C,
        session: SessionId,
        response: &DialogResponse,
        now: u64,
        authorize: impl Fn(&PermissionId) -> bool,
    ) -> Result<(), Rejection> {
        match sessions.respond(session, response, now, authorize)? {
            Outcome::Closed | Outcome::Returned => {}
            Outcome::Navigate(target, state) => {
                let pushed = registry
                    .create(&target, context)
                    .and_then(|dialog| sessions.push(session, dialog, (*state).clone(), now));
                if pushed.is_err() {
                    sessions.close(session);
                    return Err(Rejection::UnknownAction);
                }
            }
            Outcome::Submitted(submission) => {
                let key = (submission.dialog.clone(), submission.action.clone());
                let next = match self.handlers.get(&key) {
                    Some(handler) => handler(context, &submission),
                    None => Err(ComfortError::not_found("This action is not available.")),
                };
                let finished = match next {
                    Ok(next) => sessions.finish(&submission, next, now),
                    Err(error) => sessions.fail(&submission, &error, now),
                };
                if finished.is_err() {
                    sessions.close(session);
                }
            }
        }
        Ok(())
    }
}

impl<S: Clone> DialogSessions<S> {
    /// Reopens the submitted dialog with an error on top. Internal errors are
    /// replaced by a generic message.
    pub fn fail(
        &mut self,
        submission: &Submission<S>,
        error: &ComfortError,
        now: u64,
    ) -> ComfortResult<()> {
        use crate::base::ErrorKind::{Internal, Script, Storage, Transport};
        let text = match error.kind() {
            Internal | Script | Storage | Transport => "Something went wrong. Nothing was changed.",
            _ => error.message(),
        };
        let mut dialog: Dialog = self.submitted(submission)?;
        dialog.body.retain(|c| {
            !matches!(
                c,
                Component::Notice {
                    kind: NoticeKind::Error,
                    ..
                }
            )
        });
        dialog.body.insert(
            0,
            Component::Notice {
                kind: NoticeKind::Error,
                text: text.into(),
            },
        );
        self.finish(
            submission,
            Next::Replace(dialog, (*submission.state).clone()),
            now,
        )
    }
}
