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
    /// Whether a world is a favorite. Without a name it is the one the player is in.
    Favorite(Option<String>, bool),
    /// Keeps what the player wears under a name, or drops it.
    Outfit(String, bool),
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

/// Favorite worlds that exist, with the players inside.
fn favorites(rows: &[(String, usize)]) -> ComfortResult<Sheet> {
    let s = Sheet::new("favorites", "Favorite worlds", cards::DOOR)?
        .when(rows.is_empty(), |s| s.text("There are none yet."));
    let s = rows.iter().enumerate().fold(s, |s, (n, (name, inside))| {
        let label = format!("{name}, {inside} inside");
        s.types(
            &format!("go.{n}"),
            &label,
            Tone::Primary,
            format!("/warp {name}"),
        )
    });
    let s = s
        .space()
        .types("keep", "Add this world", Tone::Plain, "/favorite add");
    let s = rows.iter().enumerate().fold(s, |s, (n, (name, _))| {
        let label = format!("Remove {name}");
        s.types(
            &format!("off.{n}"),
            &label,
            Tone::Plain,
            format!("/favorite remove {name}"),
        )
    });
    Ok(s.back_to_profile())
}

fn outfits(p: &Persona) -> ComfortResult<Sheet> {
    let s = Sheet::new("outfits", "Outfits", cards::WRENCH)?
        .text("Keep what you wear now, and put all of it on again later.")
        .when(p.outfits().is_empty(), |s| s.text("There are none yet."));
    let s = p
        .outfits()
        .iter()
        .enumerate()
        .fold(s, |s, (n, (name, all))| {
            let worn = all.iter().filter_map(|raw| blocks::name((*raw).into()));
            let worn: Vec<_> = worn.collect();
            s.text(format!("{name}: {}", worn.join(", ")))
                .types(
                    &format!("wear.{n}"),
                    &format!("Wear {name}"),
                    Tone::Primary,
                    format!("/outfit wear {name}"),
                )
                .types(
                    &format!("drop.{n}"),
                    &format!("Remove {name}"),
                    Tone::Plain,
                    format!("/outfit remove {name}"),
                )
        });
    Ok(s.space()
        .write("name", "Name, letters and digits", 1, 16)
        .submit(
            "save",
            "Keep what I wear",
            Tone::Primary,
            "/outfit save {name}",
        )
        .go("back", "Back", Place::Wardrobe(0, None)))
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
            let text = match (one.feat(), one.level()) {
                (Some(id), _) => {
                    let what = achievements::requirement(id).unwrap_or_else(|| id.into());
                    format!("{label}: for {what}")
                }
                (None, Some(needs)) => format!("{label}: from level {needs}, you have {level}"),
                (None, None) => {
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
        let feats = &self.hub.feats;
        move |title| match title.feat() {
            Some(id) => account.is_some_and(|a| feats.has(a, id)),
            None => match title.level() {
                Some(needs) => level >= needs,
                None => log.is_some_and(|l| missions::has_earned(l, title, ledger::now_ms())),
            },
        }
    }

    /// One of the pages of this module, or nothing if it is another page.
    pub(super) fn own_page(&self, slot: usize, place: &Place) -> Option<ComfortResult<Sheet>> {
        let p = &self.personas[slot];
        Some(match place {
            Place::Status => status(p),
            Place::Titles => titles(p, self.level_of(slot), self.earned(slot)),
            Place::Outfits => outfits(p),
            Place::Notebook(page) => notebook(p, *page),
            Place::Writing(page) => writing(p, *page),
            _ => return None,
        })
    }

    /// Clothes that were kept under a name, without those that are not in the bag.
    pub(super) fn wear_outfit(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        name: &str,
    ) -> ComfortResult<Reply> {
        let kept = self.personas[slot].outfit(name);
        let mut outfit = kept.ok_or_else(|| ComfortError::not_found("no outfit of this name"))?;
        let owned = self.owned_clothes(state, slot);
        let mut missing = Vec::new();
        for (place, raw) in outfit.iter_mut().enumerate().filter(|(_, raw)| **raw != 0) {
            let id = u32::from(*raw);
            let fits = blocks::cloth(id).is_some_and(|c| usize::from(c.slot) == place);
            if !fits || !owned.contains(raw) {
                missing.push(blocks::name(id).unwrap_or("something".into()));
                *raw = 0;
            }
        }
        if outfit == crate::inventory::Outfit::default() {
            return Err(ComfortError::not_found("nothing of it is in your bag"));
        }
        self.dress(state, slot, account, outfit)?;
        say(match missing.is_empty() {
            true => format!("You wear {name}."),
            false => format!("You wear {name}, without {}.", missing.join(", ")),
        })
    }
    /// Favorite worlds that are still there. How many are inside one that is not listed is
    /// known only to those who may see it in the menu.
    pub(super) fn favorites(
        &self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
    ) -> ComfortResult<Sheet> {
        let names = self.personas[slot].favorites();
        favorites(&self.directory.favorites(state, account, names))
    }

    pub(super) fn wish(
        &mut self,
        state: &EngineState,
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
            Wish::Favorite(name, add) => {
                let here = self.here(state, slot).map(|(_, world)| world);
                let name = match name {
                    Some(name) => essentials::named(&name)?,
                    None => here
                        .clone()
                        .ok_or_else(|| ComfortError::not_found("you are in no world"))?,
                };
                // Says the same of a hidden world as of one that is not there.
                let known = here.as_ref() == Some(&name) || self.directory.shows(&name, account);
                let told = match (add, known) {
                    (true, false) => return Err(ComfortError::not_found("no such world")),
                    (true, _) if persona.keep(name.as_str())? => "is a favorite now",
                    (true, _) => "is a favorite already",
                    (false, _) if persona.forget(name.as_str()) => "is no favorite any more",
                    (false, _) => "is not a favorite",
                };
                (Some(format!("{name} {told}.")), None)
            }
            Wish::Outfit(name, true) => {
                persona.save_outfit(&name, self.worn[slot])?;
                (Some(format!("Kept as {name}.")), Some(Place::Outfits))
            }
            Wish::Outfit(name, false) => {
                let told = match persona.drop_outfit(&name) {
                    true => format!("{name} is removed. The clothes stay in your bag."),
                    false => "There is no outfit of this name.".into(),
                };
                (Some(told), Some(Place::Outfits))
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
    async fn a_title_of_an_achievement_is_worn_only_while_it_is_earned() -> Result<()> {
        let mut slots = super::super::tests::connections().await?;
        let (store, [id, other]) = Store::with(&slots.ledger, ["Player", "Other"]).await?;
        let engine = ComfortEngine::new(ComfortConfig::default())?;
        (slots.accounts[0], slots.writers[0]) = (Some(id), Some(id));
        slots.native_names[0] = Some("Player".into());
        slots.accounts[1] = Some(other);
        slots.native_names[1] = Some("Other".into());
        assert!(slots
            .wish(engine.state(), 0, id, Wish::Title(Title::TownPlanner))
            .is_err());
        slots.hub.feats.grant(id, "placed-2");
        slots.wish(engine.state(), 0, id, Wish::Title(Title::TownPlanner))?;
        slots.confirm_personal(engine.state(), 0, true).await;
        let worn = Some(("Player `6the Town Planner``".into(), false));
        assert_eq!(slots.tag(0), worn);
        let shown = drawn(titles(&slots.personas[0], 1, |t| {
            t.feat().is_some_and(|feat| slots.hub.feats.has(id, feat))
        }));
        assert!(shown.contains("Take off: Town Planner"), "{shown}");
        // The right is asked for again each time a name is drawn, never stored.
        slots.hub.feats = super::super::achievements::Feats::default();
        assert_eq!(slots.tag(0), Some(("Player".into(), false)));
        let shown = drawn(titles(&slots.personas[0], 1, |t| {
            t.feat().is_some_and(|feat| slots.hub.feats.has(id, feat))
        }));
        assert!(
            shown.contains("Town Planner: for place blocks: 1000"),
            "{shown}"
        );
        let kept = store.persona(id).await?;
        assert_eq!(kept, slots.personas[0], "the choice stays for later");
        // No mark of staff, no color of staff and no other name in a tag.
        for t in Title::ALL {
            if let Some(id) = t.feat() {
                assert!(
                    super::super::achievements::feat(id).is_some(),
                    "{id} is not an achievement"
                );
            }
        }
        slots.hub.feats.grant(id, "placed-2");
        let (name, _) = slots.tag(0).unwrap();
        assert!(!name.contains('@') && !name.contains("Other") && !name.contains("`1"));
        Ok(())
    }

    #[tokio::test]
    async fn a_title_is_shown_once_stored_and_survives_the_connection() -> Result<()> {
        let mut slots = super::super::tests::connections().await?;
        let (store, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
        let engine = ComfortEngine::new(ComfortConfig::default())?;
        (slots.accounts[0], slots.writers[0]) = (Some(id), Some(id));
        slots.native_names[0] = Some("Player".into());
        assert!(slots
            .wish(engine.state(), 0, id, Wish::Title(Title::BlackName))
            .is_err());
        slots.hub.standings.gain(id, u64::MAX);
        slots.wish(engine.state(), 0, id, Wish::Title(Title::BlackName))?;
        assert_eq!(
            slots.tag(0),
            Some(("Player".into(), false)),
            "not stored yet"
        );
        slots.confirm_personal(engine.state(), 0, true).await;
        assert_eq!(slots.tag(0), Some(("`bPlayer``".into(), false)));
        slots.wish(engine.state(), 0, id, Wish::Title(Title::Badge))?;
        // One change at a time, so that none overwrites another.
        slots.wish(engine.state(), 0, id, Wish::Presence(Presence::Busy))?;
        slots.confirm_personal(engine.state(), 0, true).await;
        let kept = store.persona(id).await?;
        assert_eq!(kept, slots.personas[0]);
        assert_eq!(slots.tag(0), Some(("`bPlayer``".into(), true)));
        assert_eq!(kept.presence, Presence::Online);
        Ok(())
    }
}
