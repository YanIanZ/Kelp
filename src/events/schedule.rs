use crate::base::{ComfortError, ComfortResult};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TaskId(u64);

struct Task<T> {
    payload: T,
    every: Option<u64>,
}

/// Delayed and repeating tasks on any monotonic time: ticks or milliseconds.
/// Tasks are data, which keeps them inspectable and lets the caller decide how
/// each one is executed and committed.
pub struct Schedule<T> {
    // Ordered by time, then by creation.
    tasks: BTreeMap<(u64, TaskId), Task<T>>,
    due: BTreeMap<TaskId, u64>,
    next: u64,
    capacity: usize,
}

impl<T: Clone> Schedule<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            tasks: BTreeMap::new(),
            due: BTreeMap::new(),
            next: 0,
            capacity,
        }
    }
    fn insert(&mut self, at: u64, payload: T, every: Option<u64>) -> ComfortResult<TaskId> {
        if self.tasks.len() >= self.capacity {
            return Err(ComfortError::overloaded("too many scheduled tasks"));
        }
        self.next += 1;
        let id = TaskId(self.next);
        self.tasks.insert((at, id), Task { payload, every });
        self.due.insert(id, at);
        Ok(id)
    }
    pub fn at(&mut self, time: u64, payload: T) -> ComfortResult<TaskId> {
        self.insert(time, payload, None)
    }
    /// First runs one period after `now`.
    pub fn every(&mut self, now: u64, period: u64, payload: T) -> ComfortResult<TaskId> {
        if period == 0 {
            return Err(ComfortError::validation("period must be positive"));
        }
        self.insert(now.saturating_add(period), payload, Some(period))
    }
    pub fn cancel(&mut self, id: TaskId) -> bool {
        self.due
            .remove(&id)
            .is_some_and(|at| self.tasks.remove(&(at, id)).is_some())
    }
    /// Up to `budget` due tasks in order. The rest stay due. A repeating task
    /// that fell behind runs once and then resumes its rhythm.
    pub fn run(&mut self, now: u64, budget: usize) -> Vec<(TaskId, T)> {
        let mut out = Vec::new();
        while out.len() < budget {
            let Some(entry) = self.tasks.first_entry().filter(|e| e.key().0 <= now) else {
                break;
            };
            let ((at, id), task) = entry.remove_entry();
            out.push((id, task.payload.clone()));
            match task.every {
                Some(period) => {
                    let missed = (now - at) / period + 1;
                    let next = at
                        .saturating_add(missed.saturating_mul(period))
                        .max(now.saturating_add(1));
                    self.due.insert(id, next);
                    self.tasks.insert((next, id), task);
                }
                None => drop(self.due.remove(&id)),
            }
        }
        out
    }
    pub fn len(&self) -> usize {
        self.tasks.len()
    }
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }
}
