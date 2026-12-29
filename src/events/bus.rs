use super::{DomainEvent, EventKind};
use crate::base::{ComfortError, ComfortResult, EventId, Ring};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Subscription(u64);

type Handler<C> =
    Box<dyn FnMut(&mut C, &DomainEvent, &mut Vec<DomainEvent>) -> ComfortResult<()> + Send>;
type Guard<C> = Box<dyn Fn(&C, &DomainEvent) -> ComfortResult<()> + Send + Sync>;

struct Listener<C> {
    id: Subscription,
    kind: Option<EventKind>,
    priority: i16,
    once: bool,
    handler: Handler<C>,
}

/// Trace entry for one published event.
#[derive(Clone, Debug, PartialEq)]
pub struct EventRecord {
    pub id: EventId,
    pub kind: EventKind,
    /// 0 for events from outside, more for events caused by handlers.
    pub depth: u8,
    pub handled: u16,
    pub errors: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dispatch {
    pub processed: usize,
    pub errors: usize,
    /// Left for the next call because the budget was used up.
    pub remaining: usize,
}

/// Queue of committed events. `C` is the game state handlers may use.
///
/// Guards run before an action and only read. Handlers run after the commit and
/// cannot veto or alter it: if they change state, they do so through their own
/// transactions. Handlers publish by pushing to the supplied list, so an event
/// is never delivered inside another handler.
pub struct EventBus<C> {
    listeners: Vec<Listener<C>>,
    guards: Vec<(EventKind, Guard<C>)>,
    queue: VecDeque<(DomainEvent, u8)>,
    trace: Ring<EventRecord>,
    next_id: u64,
    next_subscription: u64,
    capacity: usize,
}

const MAX_DEPTH: u8 = 8;

impl<C> EventBus<C> {
    pub fn new(capacity: usize) -> Self {
        Self {
            listeners: Vec::new(),
            guards: Vec::new(),
            queue: VecDeque::new(),
            trace: Ring::new(256),
            next_id: 0,
            next_subscription: 0,
            capacity,
        }
    }
    fn listen(
        &mut self,
        kind: Option<EventKind>,
        priority: i16,
        once: bool,
        handler: Handler<C>,
    ) -> Subscription {
        self.next_subscription += 1;
        let id = Subscription(self.next_subscription);
        // Higher priorities first, then registration order.
        let at = self.listeners.partition_point(|l| l.priority >= priority);
        self.listeners.insert(
            at,
            Listener {
                id,
                kind,
                priority,
                once,
                handler,
            },
        );
        id
    }
    /// `None` subscribes to every kind.
    pub fn on(
        &mut self,
        kind: impl Into<Option<EventKind>>,
        priority: i16,
        handler: impl FnMut(&mut C, &DomainEvent, &mut Vec<DomainEvent>) -> ComfortResult<()>
            + Send
            + 'static,
    ) -> Subscription {
        self.listen(kind.into(), priority, false, Box::new(handler))
    }
    /// Removed after its first event.
    pub fn once(
        &mut self,
        kind: EventKind,
        handler: impl FnMut(&mut C, &DomainEvent, &mut Vec<DomainEvent>) -> ComfortResult<()>
            + Send
            + 'static,
    ) -> Subscription {
        self.listen(Some(kind), 0, true, Box::new(handler))
    }
    pub fn unsubscribe(&mut self, id: Subscription) -> bool {
        let before = self.listeners.len();
        self.listeners.retain(|l| l.id != id);
        before != self.listeners.len()
    }

    /// Registers a check for [`Self::check`].
    pub fn guard(
        &mut self,
        kind: EventKind,
        guard: impl Fn(&C, &DomainEvent) -> ComfortResult<()> + Send + Sync + 'static,
    ) {
        self.guards.push((kind, Box::new(guard)));
    }
    /// Asks all guards whether the action leading to `proposed` may proceed.
    pub fn check(&self, context: &C, proposed: &DomainEvent) -> ComfortResult<()> {
        self.guards
            .iter()
            .filter(|(k, _)| *k == proposed.kind())
            .try_for_each(|(_, g)| g(context, proposed))
    }

    /// Queues an event. Call only after the change it describes is committed.
    pub fn publish(&mut self, event: DomainEvent) -> ComfortResult<()> {
        self.enqueue(event, 0)
    }
    fn enqueue(&mut self, event: DomainEvent, depth: u8) -> ComfortResult<()> {
        if self.queue.len() >= self.capacity {
            return Err(ComfortError::overloaded("event queue full"));
        }
        self.queue.push_back((event, depth));
        Ok(())
    }

    /// Delivers up to `budget` events, including those published meanwhile. An
    /// error in one handler does not affect the others.
    pub fn dispatch(&mut self, context: &mut C, budget: usize) -> Dispatch {
        let mut result = Dispatch::default();
        while result.processed < budget {
            let Some((event, depth)) = self.queue.pop_front() else {
                break;
            };
            result.processed += 1;
            self.next_id += 1;
            let kind = event.kind();
            let mut record = EventRecord {
                id: EventId::new(self.next_id).expect("positive counter"),
                kind,
                depth,
                handled: 0,
                errors: Vec::new(),
            };
            let mut caused = Vec::new();
            self.listeners.retain_mut(|l| {
                if l.kind.is_some_and(|k| k != kind) {
                    return true;
                }
                record.handled += 1;
                if let Err(e) = (l.handler)(context, &event, &mut caused) {
                    record.errors.push(e.to_string());
                }
                !l.once
            });
            for next in caused {
                let queued = if depth + 1 >= MAX_DEPTH {
                    Err(ComfortError::limit_exceeded("event recursion limit"))
                } else {
                    self.enqueue(next, depth + 1)
                };
                if let Err(e) = queued {
                    record.errors.push(e.to_string());
                }
            }
            result.errors += record.errors.len();
            self.trace.push(record);
        }
        result.remaining = self.queue.len();
        result
    }
    pub fn trace(&self) -> &Ring<EventRecord> {
        &self.trace
    }
}
