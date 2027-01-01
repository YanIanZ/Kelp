//! Things that are used on a player: fruit that colors the skin, sweets, potions, and what one
//! throws. An effect is an item and the time at which it ends. Clients draw it, and float or
//! run by themselves with the numbers that they get. Luck and spikes are decided here.
use super::*;
use crate::logon;
use crate::text::format::duration;
use Does::*;

const RED: u32 = 0x3232_ffff;
const BLUE: u32 = 0xff00_00ff;
const GREEN: u32 = 0x60ff_60ff;
const ORANGE: u32 = 0x008c_ffff;
const BRONZE: u32 = 0x2498_1fff;
const PINK: u32 = 0x9696_ffff;
const YOLK: u32 = 0x00ff_ffff;
const SAUCE: u32 = 0x0000_ffff;
const MUD: u32 = 0x505c_7fff;
const ICE: u32 = 0xff64_64ff;

/// Numbers of the bits by which clients draw something on a player.
const HORNS: u8 = 6;
const HALO: u8 = 7;
const PROOF: u8 = 10;
const FROZEN: u8 = 11;
const STINKS: u8 = 14;
const SPARKLES: u8 = 15;
const BURNS: u8 = 17;
const HAUNTED: u8 = 18;
const NEON: u8 = 28;

/// Experience in one potion, as its text promises.
const WISDOM: u64 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    Tints(u32),
    Draws(u8),
    /// More gems from blocks that are lost.
    Lucky,
    /// Up, with this gravity.
    Floats,
    /// Cannot move.
    Freezes,
    /// Neither spikes nor lava hurt.
    Protects,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// On oneself or somebody else.
    Given,
    /// At somebody, with an effect of the client where it lands.
    Thrown(i32),
    /// Only by whoever has it.
    Drunk,
    /// On somebody else.
    Offered,
    /// In the air, wherever one stands.
    Fired(i32),
}

#[derive(Debug)]
struct Potion {
    raw: u16,
    seconds: u64,
    way: Way,
    does: &'static [Does],
    /// What it does, for whoever has it.
    text: &'static str,
}
const fn p(raw: u16, seconds: u64, way: Way, does: &'static [Does], text: &'static str) -> Potion {
    Potion {
        raw,
        seconds,
        way,
        does,
        text,
    }
}
const HOUR: u64 = 3600;
const HALF: u64 = 1800;

const EGG: u16 = 874;
const ANTIDOTE: u16 = 782;
const VALENTINE: u16 = 384;
const BALLOON: u16 = 3064;
const COIN: u16 = 752;
const WISE: u16 = 1488;

#[rustfmt::skip]
const POTIONS: [Potion; 30] = [
    p(126, HALF, Way::Given, &[Draws(HORNS)], "devil horns"),
    p(128, HALF, Way::Given, &[Draws(HALO)], "a golden halo"),
    p(196, HOUR, Way::Given, &[Tints(BLUE)], "blue skin"),
    p(338, 2, Way::Given, &[Floats], "floating"),
    p(368, 6, Way::Thrown(6), &[Tints(MUD)], "covered in mud"),
    p(VALENTINE, HOUR, Way::Offered, &[Tints(PINK)], "a blush"),
    p(388, 300, Way::Given, &[Draws(STINKS)], "a distinctive smell"),
    p(528, HALF, Way::Given, &[Draws(SPARKLES), Lucky], "luck: every eighth block you lose leaves another gem"),
    p(712, 5, Way::Given, &[Tints(RED), Draws(BURNS)], "burning"),
    p(750, HALF, Way::Given, &[Draws(SPARKLES), Lucky], "luck: every eighth block you lose leaves another gem"),
    p(COIN, 0, Way::Drunk, &[], ""),
    p(ANTIDOTE, 0, Way::Given, &[], ""),
    p(834, 0, Way::Fired(40), &[], ""),
    p(EGG, 60, Way::Thrown(42), &[Tints(YOLK)], "egg on the face"),
    p(960, 5, Way::Given, &[Tints(RED), Draws(BURNS)], "burning"),
    p(962, 60, Way::Thrown(45), &[Tints(SAUCE)], "covered in tomato"),
    p(1368, 2, Way::Thrown(44), &[Tints(ICE), Draws(FROZEN), Freezes], "frozen"),
    p(WISE, 0, Way::Drunk, &[], ""),
    p(1602, HALF, Way::Given, &[Tints(GREEN)], "minty skin"),
    p(1662, 5, Way::Drunk, &[Draws(PROOF), Protects], "safe from spikes and lava"),
    p(1772, 2, Way::Given, &[Floats], "floating"),
    p(1964, HALF, Way::Given, &[Draws(HORNS)], "devil horns"),
    p(1988, HALF, Way::Given, &[Draws(HAUNTED)], "haunted"),
    p(BALLOON, 0, Way::Thrown(34), &[], ""),
    p(3742, HALF, Way::Given, &[Tints(BRONZE)], "a spray tan"),
    p(4602, 300, Way::Given, &[Draws(STINKS)], "a distinctive smell"),
    p(4672, HALF, Way::Given, &[Tints(GREEN)], "green skin"),
    p(4766, HALF, Way::Given, &[Tints(RED)], "red skin"),
    p(4982, HALF, Way::Given, &[Tints(ORANGE)], "orange skin"),
    p(5262, 60, Way::Given, &[Draws(NEON)], "neon lines"),
];

/// What the store sells of it, and for how many gems a pack. The rest grows on trees, or is
/// there for cooking and for silkworms.
#[rustfmt::skip]
pub(super) const SHELF: [(u16, u16); 19] = [
    (126, 15), (128, 40), (338, 10), (VALENTINE, 20), (388, 15), (528, 60), (712, 10), (750, 60),
    (COIN, 10), (834, 25), (960, 10), (1368, 15), (1602, 15), (1964, 15), (1988, 30),
    (BALLOON, 15), (3742, 15), (4982, 10), (5262, 20),
];
/// Sold one at a time.
pub(super) const ELIXIR: (u16, u16) = (WISE, 5000);

fn potion(raw: u32) -> Option<&'static Potion> {
    POTIONS.iter().find(|p| u32::from(p.raw) == raw)
}
pub(super) fn usable(raw: u32) -> bool {
    potion(raw).is_some()
}
pub(super) fn goods() -> impl Iterator<Item = u16> {
    SHELF.iter().map(|s| s.0).chain([ELIXIR.0])
}
impl Potion {
    /// It moves whoever gets it, or keeps them from moving.
    fn disturbs(&self) -> bool {
        self.does.iter().any(|d| matches!(d, Floats | Freezes))
    }
}

/// How a player looks and moves for now, beside the clothes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Mood {
    pub skin: Option<u32>,
    pub bits: u32,
    pub gravity: Option<f32>,
    pub lucky: bool,
    pub proof: bool,
    /// What stays when the rest is over.
    pub own: crate::inventory::Colors,
}

/// What still lasts for a player, the newest last. Forgotten when the server stops, like meals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Effects {
    lasting: Vec<(u16, u64)>,
    /// Until then nobody else may move the player again.
    rests_until: u64,
}
impl Effects {
    /// How long somebody is left alone after they were frozen or lifted.
    const REST: u64 = 10_000;

    fn add(&mut self, what: &Potion, now: u64) {
        self.lasting.retain(|l| l.0 != what.raw);
        if what.seconds > 0 {
            self.lasting.push((what.raw, now + what.seconds * 1000));
        }
        if what.disturbs() {
            self.rests_until = now + what.seconds * 1000 + Self::REST;
        }
    }
    /// Takes out what is over.
    fn expire(&mut self, now: u64) -> Vec<u16> {
        let (left, over) = self.lasting.iter().partition(|l| l.1 > now);
        self.lasting = left;
        let over: Vec<(u16, u64)> = over;
        over.into_iter().map(|l| l.0).collect()
    }
    fn over(&self, now: u64) -> bool {
        self.lasting.is_empty() && self.rests_until <= now
    }
    /// Water takes off what was thrown.
    fn wash(&mut self) {
        let thrown =
            |raw: u16| matches!(potion(raw.into()), Some(p) if matches!(p.way, Way::Thrown(_)));
        self.lasting.retain(|l| !thrown(l.0));
    }
    pub fn mood(&self, now: u64) -> Mood {
        let mut mood = Mood::default();
        let lasting = self.lasting.iter().filter(|l| l.1 > now);
        for does in lasting
            .filter_map(|l| potion(l.0.into()))
            .flat_map(|p| p.does)
        {
            match does {
                Tints(color) => mood.skin = Some(*color),
                Draws(bit) => mood.bits |= 1 << bit,
                Lucky => mood.lucky = true,
                Floats => mood.gravity = Some(-30.),
                Freezes => {}
                Protects => mood.proof = true,
            }
        }
        mood
    }
    /// A line for each that still lasts.
    pub fn lines(&self, now: u64) -> Vec<String> {
        let lasting = self.lasting.iter().filter(|l| l.1 > now);
        lasting
            .filter_map(|l| Some((potion(l.0.into())?.text, l.1 - now)))
            .map(|(text, left)| format!("Effect: {text}, {} left", duration(left)))
            .collect()
    }
}

/// An item that flies from one player to another.
pub(super) fn thrown(raw: u16, from: PlayerId, to: PlayerId, (x, y): (f32, f32)) -> Vec<u8> {
    let mut fly = vec![0u8; 61];
    (fly[0], fly[4], fly[7]) = (4, 19, 5);
    fly[12..16].copy_from_slice(&(to.get() as u32).to_le_bytes());
    fly[28..32].copy_from_slice(&(x * 32.).to_le_bytes());
    fly[32..36].copy_from_slice(&(y * 32.).to_le_bytes());
    fly[48..52].copy_from_slice(&u32::from(raw).to_le_bytes());
    fly[52..56].copy_from_slice(&(from.get() as u32).to_le_bytes());
    fly
}

impl Connections {
    pub(super) fn mood_of(&self, account: AccountId) -> Mood {
        let effects = self.hub.effects.get(&account);
        let mood = effects.map_or_else(Mood::default, |e| e.mood(ledger::now_ms()));
        Mood {
            own: self.colors_of(account),
            ..mood
        }
    }
    pub(super) fn mood(&self, slot: usize) -> Mood {
        self.writers[slot].map_or_else(Mood::default, |a| self.mood_of(a))
    }

    /// Everyone sees how a player looks now.
    pub(super) fn redraw(&mut self, state: &EngineState, slot: usize) {
        if let Some((player, world)) = self.here(state, slot) {
            let mood = self.mood(slot);
            for look in logon::dressed(player.get() as u32, &self.worn[slot], &mood) {
                self.show(state, &world, &look);
            }
        }
    }

    /// Ends what is over. Clients do not count the time.
    pub(super) fn effects_step(&mut self, state: &EngineState, now: u64) {
        let mut ended = Vec::new();
        self.hub.effects.retain(|account, effects| {
            let over = effects.expire(now);
            if !over.is_empty() {
                ended.push((*account, over));
            }
            !effects.over(now)
        });
        for (account, over) in ended {
            if let Some(slot) = self.slot_of(account) {
                self.redraw(state, slot);
            }
            for potion in over.iter().filter_map(|raw| potion((*raw).into())) {
                self.tell(account, &format!("It is over: {}.", potion.text));
            }
        }
    }

    /// The player at a tile. What is thrown goes to others first, anything else to oneself.
    fn aimed(
        &self,
        state: &EngineState,
        slot: usize,
        (x, y): (u32, u32),
        others: bool,
    ) -> Option<usize> {
        let (_, world) = self.here(state, slot)?;
        let there = |i: &usize| {
            let there = self.here(state, *i).filter(|(_, w)| *w == world);
            let body = there.and_then(|(player, _)| state.players.get(&player));
            body.is_some_and(|p| crate::building::overlaps(p.body, x, y))
        };
        let all = (0..LIMIT).filter(|i| self.writers[*i].is_some());
        all.filter(there).min_by_key(|i| (*i == slot) == others)
    }

    /// Uses one of something on the player who stands at a tile.
    pub(super) async fn consume(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        raw: u32,
        place: (u32, u32),
    ) -> ComfortResult<()> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        let potion = potion(raw).ok_or_else(|| ComfortError::not_found("nothing to use"))?;
        if self.deal_of(account).is_some() {
            return refuse("Finish your trade first.");
        }
        let thrown_at = matches!(potion.way, Way::Thrown(_) | Way::Offered);
        let target = match potion.way {
            Way::Fired(_) => slot,
            _ => match self.aimed(state, slot, place, thrown_at) {
                Some(target) => target,
                None => return refuse("Must be used on a person."),
            },
        };
        let whom = self.writers[target].ok_or_else(|| ComfortError::not_found("player"))?;
        let own = whom == account;
        match potion.way {
            Way::Drunk if !own => return refuse("Use that on yourself!"),
            Way::Offered if own => return refuse("Use that on somebody else!"),
            // Water is good for oneself as well.
            Way::Thrown(_) if own && potion.raw != BALLOON => {
                return refuse("Use that on somebody else!")
            }
            _ => {}
        }
        let now = ledger::now_ms();
        let (name, me) = (self.name_of(target), self.name_of(slot));
        if !own {
            if self.hub.relations.newest().ignores(whom, account) {
                return refuse("They don't want anything from you.");
            }
            let rests = self.hub.effects.get(&whom).map_or(0, |e| e.rests_until);
            if potion.disturbs() && rests > now {
                return refuse(&format!("Leave {name} alone for a moment."));
            }
        }
        let missing = || ComfortError::not_found("player");
        let (player, world) = self.here(state, slot).ok_or_else(missing)?;
        let (to, _) = self.here(state, target).ok_or_else(missing)?;
        let ticket = self.ledger.trash_later(account, (raw, 1)).await?;
        self.sync(state, account).await?;

        let effects = self.hub.effects.entry(whom).or_default();
        effects.expire(now);
        match potion.raw {
            ANTIDOTE => effects.lasting.clear(),
            BALLOON => effects.wash(),
            _ => effects.add(potion, now),
        }
        let middle = |id: &PlayerId| {
            let body = state.players.get(id).map(|p| p.body);
            body.map_or((0., 0.), |b| (b.x + b.width / 2., b.y + b.height / 2.))
        };
        let (from, at) = (middle(&player), middle(&to));
        let mut frames = Vec::new();
        if let Way::Thrown(effect) | Way::Fired(effect) = potion.way {
            frames.push(logon::particle(effect, at.0, at.1));
        }
        if !matches!(potion.way, Way::Fired(_)) {
            frames.push(thrown(potion.raw, player, to, from));
        }
        let mood = self.mood(target);
        frames.extend(logon::dressed(to.get() as u32, &self.worn[target], &mood));
        let item = blocks::name(raw).unwrap_or("something".into());
        let lasts = duration(potion.seconds * 1000);
        let says = |text: &str| logon::bubble(to.get() as i32, text);
        let answer = match potion.raw {
            COIN => {
                let side = ["HEADS", "TAILS"][self.farm.below(2) as usize];
                frames.push(says(side));
                frames.push(logon::console(&format!("{me} flips a coin: {side}")));
                String::new()
            }
            ANTIDOTE => {
                frames.push(says(&format!("{name} feels strangely better!")));
                String::new()
            }
            WISE => {
                self.learn(state, account, WISDOM);
                format!("You feel smarter! {WISDOM} experience.")
            }
            VALENTINE => {
                frames.push(logon::console(&format!("{name} is now {me}'s valentine!")));
                String::new()
            }
            BALLOON => format!("Splash! {name} is clean again."),
            _ if potion.does.is_empty() => String::new(),
            _ if own => format!("{item}: {} for {lasts}.", potion.text),
            _ => format!("You use {item} on {name}."),
        };
        let mut push = |account, change| {
            self.unconfirmed.push(tools::Unconfirmed {
                ticket,
                account,
                change,
            })
        };
        push(account, tools::Change::Bag(answer));
        if !own && !potion.does.is_empty() {
            let text = format!("{me} used {item} on you: {} for {lasts}.", potion.text);
            push(whom, tools::Change::Answer(text));
        }
        for frame in frames {
            let world = world.clone();
            push(account, tools::Change::Frame { world, frame });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_agree() {
        assert!(POTIONS.windows(2).all(|w| w[0].raw < w[1].raw));
        for potion in &POTIONS {
            assert_eq!(potion.does.is_empty(), potion.seconds == 0, "{potion:?}");
            assert_eq!(potion.does.is_empty(), potion.text.is_empty(), "{potion:?}");
            // Nobody else may keep a player from moving for long.
            assert!(!potion.disturbs() || potion.seconds <= 2, "{potion:?}");
            // A meal and a potion would both answer to the same item.
            assert!(!kitchen::edible(potion.raw.into()), "{potion:?}");
        }
        assert!(goods().all(|raw| usable(raw.into())));
    }

    #[test]
    fn effects_add_up_and_end() {
        let mut e = Effects::default();
        let give = |e: &mut Effects, raw: u32, now| e.add(potion(raw).unwrap(), now);
        give(&mut e, 196, 0);
        give(&mut e, 528, 0);
        give(&mut e, 4766, 0);
        let mood = e.mood(0);
        // The newest color counts.
        assert_eq!(
            (mood.skin, mood.lucky, mood.proof),
            (Some(RED), true, false)
        );
        assert_eq!(mood.bits, 1 << SPARKLES);
        // The same again starts anew, and is not there twice.
        give(&mut e, 196, 1000);
        assert_eq!((e.lasting.len(), e.mood(1000).skin), (3, Some(BLUE)));
        assert_eq!(e.lines(1000).len(), 3);
        assert_eq!(e.expire(HALF * 1000), [528, 4766]);
        assert_eq!(e.mood(HALF * 1000).skin, Some(BLUE));
        assert_eq!(e.expire(HOUR * 1000 + 1000), [196]);
        assert!(e.over(HOUR * 1000 + 1000) && e.mood(u64::MAX) == Mood::default());
    }

    #[test]
    fn water_washes_off_what_was_thrown_and_frozen_players_get_a_rest() {
        let mut e = Effects::default();
        for raw in [196, 962, 1368] {
            e.add(potion(raw).unwrap(), 0);
        }
        assert_eq!(e.mood(0).bits, 1 << FROZEN);
        e.wash();
        assert_eq!(e.lasting, [(196, HOUR * 1000)]);
        assert_eq!(e.rests_until, 2000 + Effects::REST);
        // It is remembered, although nothing lasts.
        e.lasting.clear();
        assert!(!e.over(11_999) && e.over(12_000));
        let mut e = Effects::default();
        e.add(potion(1772).unwrap(), 0);
        assert_eq!(e.mood(0).gravity, Some(-30.));
    }
}
