//! Status, titles and the notebook of a player.
use super::hub::{say, Reply};
use super::menus::{Place, Sheet};
use super::personal::Personal;
use super::*;
use crate::dialogs::{Input, Tone};
use crate::players::{Persona, Presence, Title};
use crate::text::{RichText, TextColor};

/// A change of one's own persona.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Wish {
    Presence(Presence),
    Title(Title),
    Note(usize, String),
}

/// A change on its way to the store, and what the player sees once it is there.
pub(super) struct Turned {
    pub persona: Persona,
    pub told: Option<String>,
    pub page: Option<Place>,
}

fn status(p: &Persona) -> ComfortResult<Sheet> {
    let s = Sheet::new("status", "Online Status", cards::FIST)?
        .text("Your friends see it in their list, and players who open your profile.")
        .space();
    let s = Presence::ALL.into_iter().fold(s, |s, one| {
        let name = one.name();
        let label = name[..1].to_uppercase() + &name[1..];
        match one == p.presence {
            true => s.text(RichText::new("Now: ").colored(label, TextColor::Green)),
            false => s.types(name, &label, Tone::Plain, format!("/status {name}")),
        }
    });
    Ok(s.space().types("back", "Back", Tone::Plain, "/profile"))
}

/// A name with titles as others see it.
fn styled(p: &Persona, name: &str, earned: impl Fn(Title) -> bool) -> String {
    let name = match p.shows(Title::BlackName, &earned) {
        true => format!("`b{name}``"),
        false => name.into(),
    };
    let worn = Title::ALL.into_iter().filter(|t| p.shows(*t, &earned));
    match worn.filter_map(Title::suffix).next() {
        Some(words) => format!("{name} `6{words}``"),
        None => name,
    }
}

fn titles(p: &Persona, level: u32, earned: impl Fn(Title) -> bool) -> ComfortResult<Sheet> {
    let s = Sheet::new("titles", "Title", cards::FIST)?
        .text("Everyone in your world sees the titles you wear.")
        .space();
    let s = Title::ALL.into_iter().fold(s, |s, one| {
        let (name, label) = (one.name(), one.label());
        if !earned(one) {
            let text = match one.level() {
                Some(needs) => format!("{label}: from level {needs}, you have {level}"),
                None => {
                    let mission = missions::mission_of(one).unwrap_or("a mission");
                    format!("{label}: for the mission {mission}")
                }
            };
            return s.text(RichText::default().colored(text, TextColor::Gray));
        }
        let (verb, tone) = match p.shows(one, &earned) {
            true => ("Take off", Tone::Danger),
            false => ("Wear", Tone::Primary),
        };
        s.types(
            name,
            &format!("{verb}: {label}"),
            tone,
            format!("/title {name}"),
        )
    });
    Ok(s.space().types("back", "Back", Tone::Plain, "/profile"))
}

fn notebook(p: &Persona, page: usize) -> ComfortResult<Sheet> {
    let page = page.min(Persona::PAGES - 1);
    let s = Sheet::new("notebook", "Notebook", cards::WRENCH)?
        .text(format!(
            "Page {} of {}. Only you can read it.",
            page + 1,
            Persona::PAGES
        ))
        .space();
    let note = p.note(page);
    let s = match note.is_empty() {
        true => s.text(RichText::default().colored("Nothing is written here.", TextColor::Gray)),
        false => note.split(Persona::BREAK).fold(s, |s, line| s.text(line)),
    };
    let s = s.space().button(
        "edit",
        "Edit",
        Tone::Primary,
        menus::Step::Go(Place::Writing(page)),
    );
    let s = (0..Persona::PAGES).filter(|n| *n != page).fold(s, |s, n| {
        s.go(
            &format!("page.{n}"),
            &format!("Page {}", n + 1),
            Place::Notebook(n),
        )
    });
    Ok(s.space().types("back", "Back", Tone::Plain, "/profile"))
}

fn writing(p: &Persona, page: usize) -> ComfortResult<Sheet> {
    let page = page.min(Persona::PAGES - 1);
    let field = Input::text("note", "", Persona::NOTE).with_text(p.note(page));
    Ok(Sheet::new("writing", "Notebook", cards::WRENCH)?
        .text(format!(
            "Page {}, up to 256 characters. Type (CR) for a new line.",
            page + 1
        ))
        .with(|d| d.field(field))
        .keeps_note("save", "Save", page)
        .go("back", "Cancel", Place::Notebook(page)))
}

impl Connections {
    pub(super) fn level_of(&self, slot: usize) -> u32 {
        let account = self.accounts[slot].or(self.writers[slot]);
        account.map_or(1, |a| self.hub.standings.of(a).level)
    }
    /// The name for the space above an avatar, and whether it has the badge.
    pub(super) fn tag(&self, slot: usize) -> Option<(String, bool)> {
        let name = self.native_names[slot].as_deref()?;
        let (persona, earned) = (&self.personas[slot], self.earned(slot));
        let badge = persona.shows(Title::Badge, &earned);
        Some((styled(persona, name, earned), badge))
    }
    /// Which titles a player may wear now.
    fn earned(&self, slot: usize) -> impl Fn(Title) -> bool + '_ {
        let level = self.level_of(slot);
        let account = self.accounts[slot].or(self.writers[slot]);
        let log = account.map(|a| self.hub.quests.of(a));
        move |title| match title.level() {
            Some(needs) => level >= needs,
            None => log.is_some_and(|l| missions::has_earned(l, title, ledger::now_ms())),
        }
    }

    /// One of the pages of this module, or nothing if it is another page.
    pub(super) fn own_page(&self, slot: usize, place: &Place) -> Option<ComfortResult<Sheet>> {
        let p = &self.personas[slot];
        Some(match place {
            Place::Status => status(p),
            Place::Titles => titles(p, self.level_of(slot), self.earned(slot)),
            Place::Notebook(page) => notebook(p, *page),
            Place::Writing(page) => writing(p, *page),
            _ => return None,
        })
    }

    pub(super) fn wish(
        &mut self,
        slot: usize,
        account: AccountId,
        wish: Wish,
    ) -> ComfortResult<Reply> {
        let mut persona = self.personas[slot].clone();
        let (told, page) = match wish {
            Wish::Presence(presence) => {
                persona.presence = presence;
                (Some(format!("You are {} now.", presence.name())), None)
            }
            Wish::Title(title) => {
                persona.toggle(title, self.earned(slot))?;
                (None, Some(Place::Titles))
            }
            Wish::Note(page, text) => {
                persona.write(page, &text)?;
                (None, Some(Place::Notebook(page)))
            }
        };
        let store = Store(self.ledger.records());
        let turned = Turned {
            persona,
            told,
            page,
        };
        self.save_personal(&store, account, Personal::Persona(Box::new(turned)));
        // The rest follows once it is stored.
        say("")
    }

    /// Shows what is stored now, to the player and, if the name looks different, to others.
    pub(super) fn turned(&mut self, state: &EngineState, slot: usize, turned: Turned) {
        let before = self.tag(slot);
        self.personas[slot] = turned.persona;
        let after = self.tag(slot);
        if let (Some((player, world)), Some((name, badge))) = (self.here(state, slot), &after) {
            if before != after {
                let id = player.get() as u32;
                self.show(state, &world, &crate::logon::renamed(id, name));
                self.show(state, &world, &crate::logon::country(id, *badge));
                if let Some(account) = self.accounts[slot] {
                    self.sound(account, sounds::Cue::Title);
                }
            }
        }
        if let Some(text) = turned.told {
            self.hub.answer(slot, crate::logon::console(&text).into());
        }
        let sheet = turned.page.and_then(|p| self.own_page(slot, &p));
        if let Some(Ok(packet)) = sheet.map(|s| s.and_then(|s| self.turn_to(slot, s))) {
            self.hub.answer(slot, packet);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn drawn(sheet: ComfortResult<Sheet>) -> String {
        let (dialog, _) = sheet.unwrap().finish().unwrap();
        NativeRenderer.render(&dialog, "kd_1").unwrap()
    }

    #[test]
    fn pages_offer_what_is_not_chosen_yet_and_only_what_was_earned() {
        let mut p = Persona::default();
        let shown = drawn(status(&p));
        assert!(
            !shown.contains("|online|") && shown.contains("|busy|") && shown.contains("|away|")
        );
        let at = |level: u32| move |t: Title| t.level().is_some_and(|n| level >= n);
        let shown = drawn(titles(&p, 124, at(124)));
        assert!(!shown.contains("|badge|") && shown.contains("from level 125, you have 124"));
        assert!(drawn(titles(&p, 130, at(130))).contains("Wear: Level 125"));
        p.toggle(Title::Badge, at(130)).unwrap();
        let shown = drawn(titles(&p, 130, at(130)));
        assert!(shown.contains("Take off: Level 125") && !shown.contains("|black|"));
    }

    #[test]
    fn a_note_keeps_its_lines_and_adds_no_markup() {
        let mut p = Persona::default();
        assert!(drawn(notebook(&p, 0)).contains("Nothing is written"));
        p.write(1, "one<CR>two|add_button|x|y|").unwrap();
        let shown = drawn(notebook(&p, 1));
        assert!(
            shown.contains("|one|") && !shown.contains("CR") && !shown.contains("|add_button|x"),
            "{shown}"
        );
        let shown = drawn(writing(&p, 1));
        assert!(
            shown.contains("add_text_box_input|note||one(CR)two"),
            "{shown}"
        );
        assert!(!shown.contains("|add_button|x"), "{shown}");
        // A page that does not exist is the last one.
        assert!(drawn(notebook(&p, 99)).contains("Page 5 of 5"));
    }

    #[tokio::test]
    async fn a_title_is_shown_once_stored_and_survives_the_connection() -> Result<()> {
        let mut slots = super::super::tests::connections().await?;
        let (store, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
        let engine = ComfortEngine::new(ComfortConfig::default())?;
        (slots.accounts[0], slots.writers[0]) = (Some(id), Some(id));
        slots.native_names[0] = Some("Player".into());
        assert!(slots.wish(0, id, Wish::Title(Title::BlackName)).is_err());
        slots.hub.standings.gain(id, u64::MAX);
        slots.wish(0, id, Wish::Title(Title::BlackName))?;
        assert_eq!(
            slots.tag(0),
            Some(("Player".into(), false)),
            "not stored yet"
        );
        slots.confirm_personal(engine.state(), 0, true).await;
        assert_eq!(slots.tag(0), Some(("`bPlayer``".into(), false)));
        slots.wish(0, id, Wish::Title(Title::Badge))?;
        // One change at a time, so that none overwrites another.
        slots.wish(0, id, Wish::Presence(Presence::Busy))?;
        slots.confirm_personal(engine.state(), 0, true).await;
        let kept = store.persona(id).await?;
        assert_eq!(kept, slots.personas[0]);
        assert_eq!(slots.tag(0), Some(("`bPlayer``".into(), true)));
        assert_eq!(kept.presence, Presence::Online);
        Ok(())
    }
}
