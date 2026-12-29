use crate::base::{ComfortError, ComfortResult};
use serde::{Deserialize, Serialize};

/// Zero-width, bidirectional and other characters that hide or reorder text.
fn invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}')
}

/// Removes control and invisible characters, trims, and collapses spaces.
pub fn sanitize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if c.is_control() || invisible(c) || (c == ' ' && (out.is_empty() || out.ends_with(' '))) {
            continue;
        }
        out.push(c);
    }
    out.truncate(out.trim_end().len());
    out
}

/// Search key: sanitized, lowercase. Unicode confusables are not folded.
pub fn normalize(input: &str) -> String {
    sanitize(input).to_lowercase()
}

/// Shortens to at most `max` characters including the ellipsis.
pub fn truncate(input: &str, max: usize) -> String {
    if input.chars().count() <= max {
        return input.to_owned();
    }
    let mut out: String = input.chars().take(max.saturating_sub(1)).collect();
    if max > 0 {
        out.push('…');
    }
    out
}

/// Greedy word wrap by character count. Overlong words are split.
pub fn wrap(input: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for paragraph in input.split('\n') {
        let (mut line, mut used) = (String::new(), 0);
        for word in paragraph.split_whitespace() {
            let chars: Vec<char> = word.chars().collect();
            for (i, piece) in chars.chunks(width).enumerate() {
                let space = usize::from(i == 0 && used > 0);
                if used > 0 && used + space + piece.len() > width {
                    lines.push(std::mem::take(&mut line));
                    used = 0;
                } else if space == 1 {
                    line.push(' ');
                    used += 1;
                }
                line.extend(piece);
                used += piece.len();
            }
        }
        lines.push(line);
    }
    lines
}

/// Constraints for one piece of user input. Lengths count characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRules {
    pub min: u16,
    pub max: u16,
    #[serde(default)]
    pub multiline: bool,
    #[serde(default)]
    pub ascii: bool,
}

impl TextRules {
    pub const fn line(min: u16, max: u16) -> Self {
        Self {
            min,
            max,
            multiline: false,
            ascii: false,
        }
    }
    /// Rejects rather than repairs, so stored text always equals entered text.
    pub fn check(&self, input: &str) -> ComfortResult<()> {
        let length = input.chars().count();
        let error = if length < usize::from(self.min) {
            format!("must have at least {} characters", self.min)
        } else if length > usize::from(self.max) {
            format!("must have at most {} characters", self.max)
        } else if input
            .chars()
            .any(|c| invisible(c) || (c.is_control() && !(self.multiline && c == '\n')))
        {
            "contains unsupported characters".into()
        } else if self.ascii && !input.is_ascii() {
            "must use plain letters, digits and punctuation".into()
        } else {
            return Ok(());
        };
        Err(ComfortError::validation(error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleans_and_checks() {
        assert_eq!(sanitize("  a\u{202e}\n\tb\u{0}  "), "a b");
        assert_eq!(normalize(" ÉCLAIR "), "éclair");
        assert_eq!(
            [truncate("héllo", 5), truncate("héllo", 4), truncate("x", 0)],
            ["héllo", "hél…", ""]
        );
        assert_eq!(
            wrap("one two abcdefgh\n\nz", 5),
            ["one", "two", "abcde", "fgh", "", "z"]
        );
        assert_eq!(wrap("ab cd", 5), ["ab cd"]);
        let r = TextRules::line(1, 3);
        assert!(r.check("éé").is_ok());
        for bad in ["", "abcd", "a\nb", "a\u{200b}"] {
            assert!(r.check(bad).is_err(), "{bad:?}");
        }
        assert!(TextRules {
            multiline: true,
            ..r
        }
        .check("a\nb")
        .is_ok());
    }
}
