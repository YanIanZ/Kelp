use crate::base::{DialogId, ItemId, PermissionId};
use crate::text::{Align, Rgba, RichText, TextColor, TextRules};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Validated dialog definition. Only [`super::DialogBuilder::build`] creates one.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Dialog {
    pub(super) id: DialogId,
    pub(super) title: RichText,
    pub(super) icon: Option<ItemId>,
    pub(super) theme: DialogTheme,
    pub(super) permission: Option<PermissionId>,
    pub(super) ttl_ms: Option<u64>,
    pub(super) body: Vec<Component>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) rules: Vec<super::Rule>,
}

impl Dialog {
    pub fn id(&self) -> &DialogId {
        &self.id
    }
    pub fn title(&self) -> &RichText {
        &self.title
    }
    pub fn body(&self) -> &[Component] {
        &self.body
    }
    /// Permission needed to answer any part of the dialog.
    pub fn permission(&self) -> Option<&PermissionId> {
        self.permission.as_ref()
    }
    /// Every component in display order, including nested ones.
    pub fn walk(&self) -> Vec<&Component> {
        let mut out = Vec::new();
        for c in &self.body {
            c.walk(&mut out);
        }
        out
    }
    pub fn inputs(&self) -> impl Iterator<Item = &Input> {
        self.walk().into_iter().filter_map(|c| match c {
            Component::Input(i) => Some(i),
            _ => None,
        })
    }
    pub fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.walk().into_iter().filter_map(|c| match c {
            Component::Button(b) => Some(b),
            _ => None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogTheme {
    pub background: Rgba,
    pub border: Rgba,
    /// Color of text without a color of its own.
    #[serde(default = "white")]
    pub text: TextColor,
}
fn white() -> TextColor {
    TextColor::White
}
impl DialogTheme {
    /// The look that clients give a dialog by themselves, as in the original game. Nothing is
    /// sent for the panel, and this color is the one of its texts.
    pub const CLIENT: Self = Self {
        background: Rgba([0; 4]),
        border: Rgba([0; 4]),
        text: TextColor::Cream,
    };
    /// Colors of Kelp UI, see docs/ui/DESIGN_SYSTEM.md.
    pub const KELP: Self = Self {
        background: Rgba([0x12, 0x3a, 0x2a, 0xf0]),
        border: Rgba([0x4f, 0xa8, 0x6c, 0xff]),
        text: TextColor::White,
    };
}
impl Default for DialogTheme {
    /// Colors of the existing dialog studio default.
    fn default() -> Self {
        Self {
            background: Rgba([0x10, 0x35, 0x4a, 0xeb]),
            border: Rgba([0x54, 0xe7, 0xcb, 0xff]),
            text: white(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tab {
    pub key: String,
    pub title: RichText,
    pub body: Vec<Component>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Component {
    Header(RichText),
    Subtitle(RichText),
    Text {
        text: RichText,
        align: Align,
    },
    Notice {
        kind: NoticeKind,
        text: RichText,
    },
    Divider,
    Spacer,
    /// Asset key resolved by the content manifest.
    Image {
        asset: String,
        alt: String,
    },
    Item {
        item: ItemId,
        count: u32,
        caption: RichText,
    },
    /// A player with a bar for the way to the next level. As the first part of a dialog it
    /// takes the place of the title.
    Standing {
        name: RichText,
        level: u32,
        experience: u64,
        needed: u64,
    },
    /// Line with the picture of an item, for a value that is not a count of it.
    Entry {
        item: ItemId,
        text: RichText,
    },
    Progress {
        label: RichText,
        value: u64,
        max: u64,
    },
    List(Vec<RichText>),
    Table {
        headers: Vec<RichText>,
        rows: Vec<Vec<RichText>>,
    },
    Input(Input),
    Button(Button),
    Section {
        title: RichText,
        body: Vec<Component>,
    },
    Row(Vec<Component>),
    Column(Vec<Component>),
    Grid {
        columns: u8,
        cells: Vec<Component>,
    },
    /// Only the active tab is rendered. Other tabs are selected by action `tab.KEY`.
    Tabs {
        active: String,
        tabs: Vec<Tab>,
    },
    Tooltip {
        body: Box<Component>,
        text: RichText,
    },
}

impl Component {
    /// Visible children.
    pub fn children(&self) -> &[Component] {
        match self {
            Self::Section { body, .. } | Self::Row(body) | Self::Column(body) => body,
            Self::Grid { cells, .. } => cells,
            Self::Tabs { active, tabs } => tabs
                .iter()
                .find(|t| t.key == *active)
                .map_or(&[], |t| t.body.as_slice()),
            Self::Tooltip { body, .. } => std::slice::from_ref(body),
            _ => &[],
        }
    }
    fn walk<'a>(&'a self, out: &mut Vec<&'a Self>) {
        out.push(self);
        for c in self.children() {
            c.walk(out);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonKind {
    /// Submits the form. Inputs must be valid.
    Submit,
    /// Submits the form after presenting it as consequential.
    Confirm,
    /// Runs an action without reading inputs.
    Action,
    /// Opens another registered dialog, keeping this one in history.
    Navigate(DialogId),
    /// Returns to the previous dialog, or closes the first one.
    Back,
    Close,
}

/// How much a button stands out. One `Primary` in a dialog is enough.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// The client's own look.
    #[default]
    Unset,
    Plain,
    Primary,
    Danger,
}
impl Tone {
    /// Fill and border.
    pub const fn colors(self) -> Option<(Rgba, Rgba)> {
        let (fill, edge) = match self {
            Self::Unset => return None,
            Self::Plain => ([0x1c, 0x3b, 0x54, 0xff], [0x3a, 0x65, 0x83, 0xff]),
            Self::Primary => ([0x20, 0x9b, 0x78, 0xff], [0x35, 0xd6, 0xa0, 0xff]),
            Self::Danger => ([0x4a, 0x24, 0x30, 0xff], [0xff, 0x65, 0x77, 0xff]),
        };
        Some((Rgba(fill), Rgba(edge)))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Button {
    pub action: String,
    pub label: RichText,
    pub kind: ButtonKind,
    pub icon: Option<ItemId>,
    /// An image of the client that already shows what the button does. Such buttons
    /// belong into a row. Where images are missing, the label is shown.
    pub picture: Option<&'static str>,
    pub enabled: bool,
    pub tone: Tone,
    /// The button that clients draw themselves beside the one that closes. They name no button
    /// when it is pressed, and send nothing at all when the dialog is closed.
    pub default: bool,
    /// Checked when the button is pressed, in addition to the dialog's permission.
    pub permission: Option<PermissionId>,
}

impl Button {
    pub fn new(action: &str, label: impl Into<RichText>, kind: ButtonKind) -> Self {
        Self {
            action: action.into(),
            label: label.into(),
            kind,
            icon: None,
            picture: None,
            enabled: true,
            tone: Tone::Unset,
            default: false,
            permission: None,
        }
    }
    pub fn icon(mut self, item: ItemId) -> Self {
        self.icon = Some(item);
        self
    }
    pub fn picture(mut self, path: &'static str) -> Self {
        self.picture = Some(path);
        self
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    /// For saving what is in the form. Never for something that a player could regret.
    pub fn by_default(mut self) -> Self {
        self.default = true;
        self
    }
    pub fn requires(mut self, permission: PermissionId) -> Self {
        self.permission = Some(permission);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceStyle {
    Radio,
    Dropdown,
    Items,
    Players,
    Worlds,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    /// Opaque to the client. The server only accepts keys it offered.
    pub key: String,
    pub label: RichText,
    pub enabled: bool,
}

impl Choice {
    pub fn new(key: impl Into<String>, label: impl Into<RichText>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            enabled: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    Text {
        value: String,
        rules: TextRules,
        secret: bool,
        search: bool,
    },
    Number {
        value: i64,
        min: i64,
        max: i64,
        step: u32,
        slider: bool,
    },
    Toggle {
        value: bool,
    },
    /// One item out of the bag of the player. Clients answer as soon as something is chosen,
    /// and leave the field out if nothing was.
    Item {
        value: u32,
        prompt: String,
    },
    Choice {
        options: Vec<Choice>,
        selected: Option<String>,
        style: ChoiceStyle,
    },
    /// Any number of options within `count`, both ends included.
    Multi {
        options: Vec<Choice>,
        selected: BTreeSet<String>,
        count: (u8, u8),
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Input {
    pub name: String,
    pub label: RichText,
    pub kind: InputKind,
    /// The server's value is kept and the client's is ignored.
    pub read_only: bool,
    pub error: Option<String>,
}

impl Input {
    pub fn new(name: &str, label: impl Into<RichText>, kind: InputKind) -> Self {
        Self {
            name: name.into(),
            label: label.into(),
            kind,
            read_only: false,
            error: None,
        }
    }
    pub fn text(name: &str, label: impl Into<RichText>, rules: TextRules) -> Self {
        let kind = InputKind::Text {
            value: String::new(),
            rules,
            secret: false,
            search: false,
        };
        Self::new(name, label, kind)
    }
    /// Lets the player choose an item. `value` is the one that stays if they do not.
    pub fn item(name: &str, label: impl Into<RichText>, value: u32, prompt: &str) -> Self {
        let prompt = prompt.into();
        Self::new(name, label, InputKind::Item { value, prompt })
    }
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }
    /// The initial value as text, for summaries. Secrets are never included.
    pub fn summary(&self) -> String {
        let labels = |options: &[Choice], chosen: &dyn Fn(&str) -> bool| {
            let labels = options.iter().filter(|o| chosen(&o.key));
            labels
                .map(|o| o.label.plain())
                .collect::<Vec<_>>()
                .join(", ")
        };
        match &self.kind {
            InputKind::Text { secret: true, .. } => "(hidden)".into(),
            InputKind::Text { value, .. } => value.clone(),
            InputKind::Number { value, .. } => value.to_string(),
            InputKind::Toggle { value } => if *value { "on" } else { "off" }.into(),
            InputKind::Item { value, .. } => value.to_string(),
            InputKind::Choice {
                options, selected, ..
            } => labels(options, &|k| selected.as_deref() == Some(k)),
            InputKind::Multi {
                options, selected, ..
            } => labels(options, &|k| selected.contains(k)),
        }
    }
    /// Initial content of a text input. Ignored by other kinds.
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        if let InputKind::Text { value, .. } = &mut self.kind {
            *value = text.into();
        }
        self
    }
}
