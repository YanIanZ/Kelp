use super::component::*;
use super::validate;
use crate::base::{page::Page, ComfortResult, DialogId, ItemId, PermissionId};
use crate::text::{Align, RichText, TextRules};

/// Fluent dialog construction. Mistakes are reported by [`Self::build`].
/// Nested layouts use the same type, so every component works at every level.
#[derive(Clone, Debug, Default)]
pub struct DialogBuilder {
    id: String,
    title: RichText,
    icon: Option<ItemId>,
    theme: DialogTheme,
    permission: Option<PermissionId>,
    ttl_ms: Option<u64>,
    body: Vec<Component>,
    rules: Vec<super::Rule>,
}

impl Dialog {
    #[allow(clippy::new_ret_no_self)] // Dialogs exist only after validation.
    pub fn new(id: &str) -> DialogBuilder {
        DialogBuilder {
            id: id.into(),
            ..DialogBuilder::default()
        }
    }
}

type Nested = fn(DialogBuilder) -> DialogBuilder;

impl DialogBuilder {
    pub fn title(mut self, title: impl Into<RichText>) -> Self {
        self.title = title.into();
        self
    }
    /// Icon shown beside the title.
    pub fn icon(mut self, item: ItemId) -> Self {
        self.icon = Some(item);
        self
    }
    pub fn theme(mut self, theme: DialogTheme) -> Self {
        self.theme = theme;
        self
    }
    pub fn requires(mut self, permission: PermissionId) -> Self {
        self.permission = Some(permission);
        self
    }
    /// Overrides the default lifetime of an unanswered dialog.
    pub fn expires_after(mut self, ms: u64) -> Self {
        self.ttl_ms = Some(ms);
        self
    }

    pub fn component(mut self, component: Component) -> Self {
        self.body.push(component);
        self
    }
    /// Adds a reusable fragment.
    pub fn include(self, fragment: impl FnOnce(Self) -> Self) -> Self {
        fragment(self)
    }
    /// Adds a fragment only if `condition` holds.
    pub fn when(self, condition: bool, fragment: impl FnOnce(Self) -> Self) -> Self {
        if condition {
            fragment(self)
        } else {
            self
        }
    }
    /// Adds a fragment per item.
    pub fn each<T>(
        self,
        items: impl IntoIterator<Item = T>,
        fragment: impl FnMut(Self, T) -> Self,
    ) -> Self {
        items.into_iter().fold(self, fragment)
    }

    pub fn header(self, text: impl Into<RichText>) -> Self {
        self.component(Component::Header(text.into()))
    }
    pub fn subtitle(self, text: impl Into<RichText>) -> Self {
        self.component(Component::Subtitle(text.into()))
    }
    pub fn text(self, text: impl Into<RichText>) -> Self {
        self.aligned(text, Align::Left)
    }
    pub fn aligned(self, text: impl Into<RichText>, align: Align) -> Self {
        self.component(Component::Text {
            text: text.into(),
            align,
        })
    }
    pub fn notice(self, kind: NoticeKind, text: impl Into<RichText>) -> Self {
        self.component(Component::Notice {
            kind,
            text: text.into(),
        })
    }
    pub fn divider(self) -> Self {
        self.component(Component::Divider)
    }
    pub fn spacer(self) -> Self {
        self.component(Component::Spacer)
    }
    pub fn image(self, asset: &str, alt: &str) -> Self {
        self.component(Component::Image {
            asset: asset.into(),
            alt: alt.into(),
        })
    }
    pub fn item(self, item: ItemId, count: u32, caption: impl Into<RichText>) -> Self {
        self.component(Component::Item {
            item,
            count,
            caption: caption.into(),
        })
    }
    pub fn entry(self, item: ItemId, text: impl Into<RichText>) -> Self {
        self.component(Component::Entry {
            item,
            text: text.into(),
        })
    }
    pub fn standing(
        self,
        name: impl Into<RichText>,
        level: u32,
        experience: u64,
        needed: u64,
    ) -> Self {
        self.component(Component::Standing {
            name: name.into(),
            level,
            experience,
            needed,
        })
    }
    pub fn progress(self, label: impl Into<RichText>, value: u64, max: u64) -> Self {
        self.component(Component::Progress {
            label: label.into(),
            value,
            max,
        })
    }
    pub fn list<T: Into<RichText>>(self, items: impl IntoIterator<Item = T>) -> Self {
        self.component(Component::List(items.into_iter().map(Into::into).collect()))
    }
    pub fn table<T: Into<RichText>>(
        self,
        headers: impl IntoIterator<Item = T>,
        rows: Vec<Vec<RichText>>,
    ) -> Self {
        let headers = headers.into_iter().map(Into::into).collect();
        self.component(Component::Table { headers, rows })
    }

    /// Builds a nested layout. Its rules apply to the whole dialog.
    fn nest(&mut self, body: impl FnOnce(Self) -> Self) -> Vec<Component> {
        let nested = body(Self::default());
        self.rules.extend(nested.rules);
        nested.body
    }
    pub fn section(mut self, title: impl Into<RichText>, body: impl FnOnce(Self) -> Self) -> Self {
        let body = self.nest(body);
        self.component(Component::Section {
            title: title.into(),
            body,
        })
    }
    pub fn row(mut self, body: impl FnOnce(Self) -> Self) -> Self {
        let body = self.nest(body);
        self.component(Component::Row(body))
    }
    pub fn column(mut self, body: impl FnOnce(Self) -> Self) -> Self {
        let body = self.nest(body);
        self.component(Component::Column(body))
    }
    pub fn grid(mut self, columns: u8, body: impl FnOnce(Self) -> Self) -> Self {
        let cells = self.nest(body);
        self.component(Component::Grid { columns, cells })
    }
    /// Tabs are `(key, title, body)`. The dialog is rebuilt when the tab changes.
    /// Rules of hidden tabs apply once their tab is active.
    pub fn tabs(mut self, active: &str, tabs: &[(&str, &str, Nested)]) -> Self {
        let mut built = Vec::with_capacity(tabs.len());
        for (key, title, body) in tabs {
            let nested = body(Self::default());
            if *key == active {
                self.rules.extend(nested.rules);
            }
            built.push(Tab {
                key: (*key).into(),
                title: RichText::new(*title),
                body: nested.body,
            });
        }
        let tabs = built;
        self.component(Component::Tabs {
            active: active.into(),
            tabs,
        })
    }
    /// Wraps the component added last.
    pub fn tooltip(mut self, text: impl Into<RichText>) -> Self {
        if let Some(last) = self.body.pop() {
            self.body.push(Component::Tooltip {
                body: Box::new(last),
                text: text.into(),
            });
        }
        self
    }

    pub fn field(self, input: Input) -> Self {
        self.component(Component::Input(input))
    }
    /// Required single line of up to 64 characters.
    pub fn input(self, name: &str, label: &str) -> Self {
        self.field(Input::text(name, label, TextRules::line(1, 64)))
    }
    pub fn multiline(self, name: &str, label: &str, max: u16) -> Self {
        let rules = TextRules {
            multiline: true,
            ..TextRules::line(0, max)
        };
        self.field(Input::text(name, label, rules))
    }
    /// The value is redacted from debug output and never rendered back.
    pub fn password(self, name: &str, label: &str) -> Self {
        let kind = InputKind::Text {
            value: String::new(),
            rules: TextRules::line(1, 128),
            secret: true,
            search: false,
        };
        self.field(Input::new(name, label, kind))
    }
    pub fn search(self, name: &str, query: &str) -> Self {
        let kind = InputKind::Text {
            value: query.into(),
            rules: TextRules::line(0, 32),
            secret: false,
            search: true,
        };
        self.field(Input::new(name, "Search", kind))
    }
    pub fn number(self, name: &str, label: &str, value: i64, min: i64, max: i64) -> Self {
        let kind = InputKind::Number {
            value,
            min,
            max,
            step: 1,
            slider: false,
        };
        self.field(Input::new(name, label, kind))
    }
    pub fn slider(
        self,
        name: &str,
        label: &str,
        value: i64,
        (min, max): (i64, i64),
        step: u32,
    ) -> Self {
        let kind = InputKind::Number {
            value,
            min,
            max,
            step,
            slider: true,
        };
        self.field(Input::new(name, label, kind))
    }
    pub fn toggle(self, name: &str, label: &str, value: bool) -> Self {
        self.field(Input::new(name, label, InputKind::Toggle { value }))
    }
    pub fn choice(
        self,
        name: &str,
        label: &str,
        style: ChoiceStyle,
        options: Vec<Choice>,
        selected: Option<&str>,
    ) -> Self {
        let selected = selected.map(str::to_owned);
        self.field(Input::new(
            name,
            label,
            InputKind::Choice {
                options,
                selected,
                style,
            },
        ))
    }

    /// Any number of options within `count`.
    pub fn multi_choice(
        self,
        name: &str,
        label: &str,
        options: Vec<Choice>,
        selected: &[&str],
        count: (u8, u8),
    ) -> Self {
        let selected = selected.iter().map(|s| s.to_string()).collect();
        self.field(Input::new(
            name,
            label,
            InputKind::Multi {
                options,
                selected,
                count,
            },
        ))
    }
    /// Condition that involves several inputs, checked after each input alone.
    pub fn rule(mut self, rule: super::Rule) -> Self {
        self.rules.push(rule);
        self
    }
    /// Labelled values, one per line.
    pub fn details<K: std::fmt::Display, V: Into<RichText>>(
        self,
        rows: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        self.each(rows, |d, (key, value)| {
            d.text(RichText::new(format!("{key}: ")).append(value.into()))
        })
    }

    pub fn push_button(self, button: Button) -> Self {
        self.component(Component::Button(button))
    }
    /// Submits the form.
    pub fn button(self, action: &str, label: &str) -> Self {
        self.push_button(Button::new(action, label, ButtonKind::Submit))
    }
    pub fn confirm_button(self, action: &str, label: &str) -> Self {
        self.push_button(Button::new(action, label, ButtonKind::Confirm))
    }
    /// Runs without validating inputs.
    pub fn action_button(self, action: &str, label: &str) -> Self {
        self.push_button(Button::new(action, label, ButtonKind::Action))
    }
    pub fn navigate_button(self, target: DialogId, label: &str) -> Self {
        let action = format!("go.{target}");
        self.push_button(Button::new(&action, label, ButtonKind::Navigate(target)))
    }
    pub fn back_button(self, label: &str) -> Self {
        self.push_button(Button::new("back", label, ButtonKind::Back))
    }
    pub fn close_button(self, label: &str) -> Self {
        self.push_button(Button::new("close", label, ButtonKind::Close))
    }
    /// Page position with `page.previous` and `page.next` actions.
    pub fn pager<T>(self, page: &Page<T>) -> Self {
        let button = |action, label, on| Button::new(action, label, ButtonKind::Action).enabled(on);
        let (previous, next) = (page.has_previous(), page.has_next());
        let text = format!("Page {} of {}", page.number + 1, page.pages);
        self.row(|r| {
            r.push_button(button("page.previous", "Previous", previous))
                .text(text)
                .push_button(button("page.next", "Next", next))
        })
    }

    pub fn build(self) -> ComfortResult<Dialog> {
        let dialog = Dialog {
            id: DialogId::parse(&self.id)?,
            title: self.title,
            icon: self.icon,
            theme: self.theme,
            permission: self.permission,
            ttl_ms: self.ttl_ms,
            body: self.body,
            rules: self.rules,
        };
        validate::dialog(&dialog)?;
        Ok(dialog)
    }
}
