use super::response::{annotate, validate, DialogResponse, FieldErrors, Values};
use super::{ButtonKind, Dialog};
use crate::base::{ComfortError, ComfortResult, DialogId, IdempotencyKey, PermissionId, SessionId};
use std::collections::hash_map::RandomState;
use std::collections::BTreeMap;
use std::hash::BuildHasher;
use std::sync::Arc;

const MAX_HISTORY: usize = 8;
const MAX_INVALID: u8 = 16;

struct Open<S> {
    dialog: Arc<Dialog>,
    state: Arc<S>,
    token: String,
    expires_at: u64,
    invalid: u8,
    /// Accepted and waiting for [`DialogSessions::finish`].
    busy: bool,
}

/// Dialogs shown to connected players. `S` is server-owned context such as a
/// quoted price or a target tile, and is never sent to the client.
///
/// A token identifies one showing of one dialog to one session. It is consumed
/// by the first accepted answer, so duplicates and replays find nothing.
pub struct DialogSessions<S> {
    stacks: BTreeMap<SessionId, Vec<Open<S>>>,
    ttl_ms: u64,
    next: u64,
    salt: RandomState,
}

/// Accepted answer.
#[derive(Clone, Debug)]
pub struct Submission<S> {
    pub session: SessionId,
    pub dialog: DialogId,
    pub action: String,
    /// Empty unless the button submits the form.
    pub values: Values,
    pub state: Arc<S>,
    token: String,
}

impl<S> Submission<S> {
    /// Stable key for the transaction this answer causes.
    pub fn idempotency_key(&self) -> ComfortResult<IdempotencyKey> {
        IdempotencyKey::parse(format!("dialog:{}", self.token))
    }
}

/// Result of an answer that was not rejected.
#[derive(Debug)]
pub enum Outcome<S> {
    /// Run the action, then call [`DialogSessions::finish`].
    Submitted(Submission<S>),
    /// Open the target with [`DialogSessions::push`].
    Navigate(DialogId, Arc<S>),
    /// The previous dialog is current again and must be rendered.
    Returned,
    Closed,
}

#[derive(Debug, PartialEq)]
pub enum Rejection {
    /// Unknown, replaced, already answered or belonging to another session.
    Stale,
    Expired,
    Forbidden,
    /// Action that is not offered or is disabled.
    UnknownAction,
    /// The dialog stays open, annotated with the messages.
    Invalid(FieldErrors),
}

impl<S> DialogSessions<S> {
    pub fn new(ttl_ms: u64) -> Self {
        Self {
            stacks: BTreeMap::new(),
            ttl_ms,
            next: 0,
            salt: RandomState::new(),
        }
    }

    fn entry(&mut self, dialog: Dialog, state: Arc<S>, now: u64) -> Open<S> {
        self.next += 1;
        Open {
            expires_at: now.saturating_add(dialog.ttl_ms.unwrap_or(self.ttl_ms)),
            dialog: Arc::new(dialog),
            state,
            // Unique by counter. The salted half avoids collisions across restarts.
            token: format!("kd_{:x}_{:016x}", self.next, self.salt.hash_one(self.next)),
            invalid: 0,
            busy: false,
        }
    }

    /// Shows a dialog, discarding whatever the session had open.
    pub fn open(&mut self, session: SessionId, dialog: Dialog, state: S, now: u64) {
        let open = self.entry(dialog, Arc::new(state), now);
        self.stacks.insert(session, vec![open]);
    }

    /// Shows a dialog on top of the current one, which `Back` returns to.
    pub fn push(
        &mut self,
        session: SessionId,
        dialog: Dialog,
        state: S,
        now: u64,
    ) -> ComfortResult<()> {
        if self
            .stacks
            .get(&session)
            .is_some_and(|s| s.len() >= MAX_HISTORY)
        {
            return Err(ComfortError::limit_exceeded("too many nested dialogs"));
        }
        let open = self.entry(dialog, Arc::new(state), now);
        let stack = self.stacks.entry(session).or_default();
        if let Some(top) = stack.last_mut() {
            top.busy = false;
        }
        stack.push(open);
        Ok(())
    }

    /// Current dialog and the token to render it with.
    pub fn current(&self, session: SessionId) -> Option<(&Dialog, &str)> {
        let top = self.stacks.get(&session)?.last()?;
        (!top.busy).then_some((top.dialog.as_ref(), top.token.as_str()))
    }

    /// State of the dialog on top, also while an answer is being worked on.
    pub fn state(&self, session: SessionId) -> Option<&S> {
        Some(&self.stacks.get(&session)?.last()?.state)
    }

    /// Validates an answer. `authorize` must evaluate permissions as of now.
    pub fn respond(
        &mut self,
        session: SessionId,
        response: &DialogResponse,
        now: u64,
        authorize: impl Fn(&PermissionId) -> bool,
    ) -> Result<Outcome<S>, Rejection> {
        let stack = self.stacks.get_mut(&session).ok_or(Rejection::Stale)?;
        let top = stack.last_mut().ok_or(Rejection::Stale)?;
        if top.busy || top.token != response.token {
            return Err(Rejection::Stale);
        }
        if now >= top.expires_at {
            self.stacks.remove(&session);
            return Err(Rejection::Expired);
        }
        let default = || {
            let button = top.dialog.buttons().find(|b| b.default && b.enabled);
            button.map(|b| b.action.clone())
        };
        let Some(action) = &response.action.clone().or_else(default) else {
            self.stacks.remove(&session);
            return Ok(Outcome::Closed);
        };
        let submission = |values| Submission {
            session,
            dialog: top.dialog.id().clone(),
            action: action.clone(),
            values,
            state: top.state.clone(),
            token: top.token.clone(),
        };
        let Some(button) = top
            .dialog
            .buttons()
            .find(|b| b.enabled && b.action == *action)
        else {
            // Selecting a tab has no form semantics.
            if has_tab(&top.dialog, action) && permitted(&top.dialog, None, &authorize) {
                let s = submission(Values::default());
                top.busy = true;
                return Ok(Outcome::Submitted(s));
            }
            return Err(Rejection::UnknownAction);
        };
        let kind = button.kind.clone();
        if kind == ButtonKind::Close {
            self.stacks.remove(&session);
            return Ok(Outcome::Closed);
        }
        if kind == ButtonKind::Back {
            return Ok(if self.back(session, now) {
                Outcome::Returned
            } else {
                Outcome::Closed
            });
        }
        if !permitted(&top.dialog, button.permission.as_ref(), &authorize) {
            return Err(Rejection::Forbidden);
        }
        match kind {
            ButtonKind::Navigate(target) => {
                let state = top.state.clone();
                top.busy = true;
                Ok(Outcome::Navigate(target, state))
            }
            ButtonKind::Submit | ButtonKind::Confirm => {
                match validate(&top.dialog, &response.fields) {
                    Ok(values) => {
                        let s = submission(values);
                        top.busy = true;
                        Ok(Outcome::Submitted(s))
                    }
                    Err(errors) => {
                        annotate(Arc::make_mut(&mut top.dialog), &response.fields, &errors);
                        top.invalid += 1;
                        if top.invalid >= MAX_INVALID {
                            self.stacks.remove(&session);
                        }
                        Err(Rejection::Invalid(errors))
                    }
                }
            }
            _ => {
                let s = submission(Values::default());
                top.busy = true;
                Ok(Outcome::Submitted(s))
            }
        }
    }

    /// Completes a submission, possibly long after it was accepted. Fails if the
    /// player disconnected or opened something else in the meantime.
    pub fn finish(
        &mut self,
        submission: &Submission<S>,
        next: Next<S>,
        now: u64,
    ) -> ComfortResult<()> {
        let session = submission.session;
        let current = self
            .stacks
            .get(&session)
            .and_then(|s| s.last())
            .is_some_and(|top| top.busy && top.token == submission.token);
        if !current {
            return Err(ComfortError::conflict("dialog is no longer open"));
        }
        match next {
            Next::Close => {
                self.stacks.remove(&session);
            }
            Next::Back => {
                self.back(session, now);
            }
            Next::Stay => self.renew(session, now),
            Next::Replace(dialog, state) => {
                let open = self.entry(dialog, Arc::new(state), now);
                if let Some(top) = self.stacks.get_mut(&session).and_then(|s| s.last_mut()) {
                    *top = open;
                }
            }
            Next::Push(dialog, state) => {
                self.renew(session, now);
                self.push(session, dialog, state, now)?;
            }
        }
        Ok(())
    }

    pub(super) fn submitted(&self, submission: &Submission<S>) -> ComfortResult<Dialog> {
        self.stacks
            .get(&submission.session)
            .and_then(|s| s.last())
            .filter(|top| top.token == submission.token)
            .map(|top| (*top.dialog).clone())
            .ok_or_else(|| ComfortError::conflict("dialog is no longer open"))
    }

    /// Issues a fresh token for the dialog on top. Old answers become stale.
    fn renew(&mut self, session: SessionId, now: u64) {
        let Some(top) = self.stacks.get_mut(&session).and_then(Vec::pop) else {
            return;
        };
        let dialog = Arc::try_unwrap(top.dialog).unwrap_or_else(|d| (*d).clone());
        let open = self.entry(dialog, top.state, now);
        self.stacks.entry(session).or_default().push(open);
    }

    /// Returns whether a previous dialog is now current.
    pub fn back(&mut self, session: SessionId, now: u64) -> bool {
        let Some(stack) = self.stacks.get_mut(&session) else {
            return false;
        };
        stack.pop();
        if stack.is_empty() {
            self.stacks.remove(&session);
            return false;
        }
        self.renew(session, now);
        true
    }

    /// Call on disconnect, logout and world exit.
    pub fn close(&mut self, session: SessionId) {
        self.stacks.remove(&session);
    }

    /// Drops unanswered dialogs and returns their sessions. Submissions in
    /// progress are kept so that their results can still be shown.
    pub fn expire(&mut self, now: u64) -> Vec<SessionId> {
        let expired: Vec<_> = self
            .stacks
            .iter()
            .filter(|(_, s)| s.last().is_none_or(|t| !t.busy && now >= t.expires_at))
            .map(|(id, _)| *id)
            .collect();
        for id in &expired {
            self.stacks.remove(id);
        }
        expired
    }
}

fn permitted(
    dialog: &Dialog,
    extra: Option<&PermissionId>,
    check: &impl Fn(&PermissionId) -> bool,
) -> bool {
    dialog.permission().into_iter().chain(extra).all(check)
}

fn has_tab(dialog: &Dialog, action: &str) -> bool {
    let Some(key) = action.strip_prefix("tab.") else {
        return false;
    };
    dialog.walk().into_iter().any(
        |c| matches!(c, super::Component::Tabs { tabs, .. } if tabs.iter().any(|t| t.key == key)),
    )
}

/// What to show after an action.
#[derive(Debug)]
pub enum Next<S> {
    Close,
    Back,
    /// Show the same dialog again.
    Stay,
    Replace(Dialog, S),
    Push(Dialog, S),
}
