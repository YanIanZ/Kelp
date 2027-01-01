//! Two lines in front of the control socket. Checking a password is slow and anybody can ask
//! for it, so those who bring a token from an earlier login do not stand behind them.
use std::collections::VecDeque;

/// How many wait in each line. Whoever comes later is refused at once instead of growing it.
pub(super) const ROOM: usize = 16;
/// Of those with a token, how many are served in a row while somebody else waits.
const ROW: usize = 3;

pub(super) struct Lines<T> {
    tokens: VecDeque<T>,
    passwords: VecDeque<T>,
    row: usize,
}
impl<T> Lines<T> {
    pub fn new() -> Self {
        Self {
            tokens: VecDeque::new(),
            passwords: VecDeque::new(),
            row: 0,
        }
    }
    /// Gives it back if there is no room.
    pub fn join(&mut self, one: T, has_token: bool) -> Result<(), T> {
        let line = match has_token {
            true => &mut self.tokens,
            false => &mut self.passwords,
        };
        if line.len() >= ROOM {
            return Err(one);
        }
        line.push_back(one);
        Ok(())
    }
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty() && self.passwords.is_empty()
    }
    /// First come, first served within a line. Neither line can make the other wait forever.
    pub fn next(&mut self) -> Option<T> {
        let turn = self.passwords.is_empty() || self.row < ROW;
        if let Some(one) = self.tokens.pop_front_if(|_| turn) {
            self.row += 1;
            return Some(one);
        }
        self.row = 0;
        self.passwords.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_lines_move_and_neither_grows_without_end() {
        let mut lines = Lines::new();
        for n in 0..ROOM + 5 {
            assert_eq!(lines.join(100 + n, false).is_ok(), n < ROOM);
        }
        // A flood of passwords takes no room from the others.
        for n in 0..7 {
            assert!(lines.join(n, true).is_ok());
        }
        let first: Vec<_> = (0..9).filter_map(|_| lines.next()).collect();
        assert_eq!(first, [0, 1, 2, 100, 3, 4, 5, 101, 6]);
        let rest: Vec<_> = std::iter::from_fn(|| lines.next()).collect();
        assert_eq!(rest, (102..100 + ROOM).collect::<Vec<_>>());
        assert!(lines.is_empty());
        // A flood of tokens does not lock out new players either.
        for n in 0..ROOM {
            lines.join(n, true).unwrap();
        }
        assert_eq!(lines.join(99, true), Err(99));
        lines.join(100, false).unwrap();
        let place = (0..).find(|_| lines.next() == Some(100));
        assert!(place.is_some_and(|n| n <= ROW));
    }
}
