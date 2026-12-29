use crate::base::{ComfortError, ComfortResult};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Palette shared by all renderers. Covers every native code that the dialog
/// studio accepts. CSS values are approximations for local previews.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextColor {
    #[default]
    Default,
    White,
    Green,
    Red,
    Gold,
    Yellow,
    SoftWhite,
    Aqua,
    Blue,
    Purple,
    Gray,
    Orange,
    Cream,
    Pink,
}

impl TextColor {
    const CODED: [Self; 13] = [
        Self::White,
        Self::Green,
        Self::Red,
        Self::Gold,
        Self::Yellow,
        Self::SoftWhite,
        Self::Aqua,
        Self::Blue,
        Self::Purple,
        Self::Gray,
        Self::Orange,
        Self::Cream,
        Self::Pink,
    ];
    /// Inverse of [`Self::native_code`]. The reset code is not a color.
    pub fn from_native_code(code: char) -> Option<Self> {
        Self::CODED.into_iter().find(|c| c.native_code() == code)
    }
    pub const fn native_code(self) -> char {
        match self {
            Self::Default => '`',
            Self::White => 'w',
            Self::Green => '2',
            Self::Red => '4',
            Self::Gold => '6',
            Self::Yellow => '9',
            Self::SoftWhite => '0',
            Self::Aqua => '1',
            Self::Blue => '3',
            Self::Purple => '5',
            Self::Gray => '7',
            Self::Orange => '8',
            Self::Cream => 'o',
            Self::Pink => 'p',
        }
    }
    pub const fn css(self) -> &'static str {
        match self {
            Self::Default => "inherit",
            Self::White => "#ffffff",
            Self::Green => "#4fd16a",
            Self::Red => "#ff6b6b",
            Self::Gold => "#e8a33d",
            Self::Yellow => "#f5e663",
            Self::SoftWhite => "#f0f0f0",
            Self::Aqua => "#a8f0ff",
            Self::Blue => "#8fc7ff",
            Self::Purple => "#d08cff",
            Self::Gray => "#b5b5b5",
            Self::Orange => "#ff9a3d",
            Self::Cream => "#fce6ba",
            Self::Pink => "#ffb8c6",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    /// Parses exactly eight hexadecimal digits.
    pub fn parse(hex: &str) -> ComfortResult<Self> {
        if hex.len() != 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ComfortError::validation("color must be RRGGBBAA"));
        }
        u32::from_str_radix(hex, 16)
            .map(|v| Self(v.to_be_bytes()))
            .map_err(|_| ComfortError::validation("color must be RRGGBBAA"))
    }
}
impl fmt::Display for Rgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08X}", u32::from_be_bytes(self.0))
    }
}
impl TryFrom<String> for Rgba {
    type Error = ComfortError;
    fn try_from(s: String) -> ComfortResult<Self> {
        Self::parse(&s)
    }
}
impl From<Rgba> for String {
    fn from(c: Rgba) -> String {
        c.to_string()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub color: TextColor,
    pub bold: bool,
    pub italic: bool,
}

impl From<TextColor> for TextStyle {
    fn from(color: TextColor) -> Self {
        Self {
            color,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Span {
    text: String,
    #[serde(default)]
    style: TextStyle,
}

/// Styled text. Doubles as its own builder.
///
/// ```
/// use kelp_server::text::{RichText, TextColor};
/// let line = RichText::new("Welcome, ").colored("`4Mallory", TextColor::Gold);
/// assert_eq!(line.plain(), "Welcome, `4Mallory");
/// assert_eq!(line.native(), "Welcome, `6'4Mallory``");
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RichText {
    spans: Vec<Span>,
}

impl RichText {
    pub fn new(text: impl Into<String>) -> Self {
        Self::default().text(text)
    }
    pub fn text(self, text: impl Into<String>) -> Self {
        self.styled(text, TextStyle::default())
    }
    pub fn colored(self, text: impl Into<String>, color: TextColor) -> Self {
        self.styled(text, color.into())
    }
    pub fn styled(mut self, text: impl Into<String>, style: TextStyle) -> Self {
        let text = text.into();
        match self.spans.last_mut() {
            _ if text.is_empty() => {}
            Some(last) if last.style == style => last.text.push_str(&text),
            _ => self.spans.push(Span { text, style }),
        }
        self
    }
    pub fn append(self, other: Self) -> Self {
        other
            .spans
            .into_iter()
            .fold(self, |all, span| all.styled(span.text, span.style))
    }
    /// Highlights a player, world or item name consistently.
    pub fn reference(self, name: &str) -> Self {
        self.colored(name, TextColor::Gold)
    }
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }
    pub fn char_count(&self) -> usize {
        self.spans.iter().map(|s| s.text.chars().count()).sum()
    }
    pub fn plain(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
    /// Client color codes. Bold and italic have no native equivalent and are dropped.
    pub fn native(&self) -> String {
        let mut out = String::new();
        for span in &self.spans {
            let text = escape_native(&span.text);
            if span.style.color == TextColor::Default {
                out.push_str(&text);
            } else {
                out.push('`');
                out.push(span.style.color.native_code());
                out.push_str(&text);
                out.push_str("``");
            }
        }
        out
    }
    pub fn html(&self) -> String {
        let mut out = String::new();
        for span in &self.spans {
            let text = escape_html(&span.text);
            if span.style == TextStyle::default() {
                out.push_str(&text);
                continue;
            }
            out.push_str(&format!(
                "<span style=\"color:{}{}{}\">{text}</span>",
                span.style.color.css(),
                if span.style.bold {
                    ";font-weight:bold"
                } else {
                    ""
                },
                if span.style.italic {
                    ";font-style:italic"
                } else {
                    ""
                },
            ));
        }
        out
    }
}

impl From<&str> for RichText {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}
impl From<String> for RichText {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

/// Makes text safe inside one field of the line-oriented native dialog format:
/// no color codes, field separators, new lines or `<CR>` tags.
pub fn escape_native(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '`' => '\'',
            '|' => '/',
            '<' => '(',
            '>' => ')',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_codes_are_unique_and_reversible() {
        for code in "w0123456789op".chars() {
            let color = TextColor::from_native_code(code).unwrap();
            assert_eq!(color.native_code(), code);
        }
        assert_eq!(TextColor::from_native_code('`'), None);
        assert_eq!(TextColor::from_native_code('x'), None);
    }
    #[test]
    fn content_cannot_escape_any_renderer() {
        let t = RichText::new("a")
            .text("b|\nend_dialog|x<CR>`4")
            .colored("", TextColor::Red);
        assert_eq!(t.native(), "ab/ end_dialog/x(CR)'4");
        let html = RichText::default()
            .colored("<b onclick='x'>", TextColor::Red)
            .html();
        assert!(!html.contains("<b") && html.contains("&#39;x&#39;"));
        assert_eq!(Rgba::parse("0A0b0C0d").unwrap().to_string(), "0A0B0C0D");
        assert!(Rgba::parse("+A0b0C0d").is_err());
    }
}
