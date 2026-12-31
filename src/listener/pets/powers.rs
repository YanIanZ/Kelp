//! What battle pets can do. Every item that makes one has a power, with the numbers that players
//! have written down on the wiki. Seconds become rounds in `battle`.
use super::battle::{rounds, Sky};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::listener) enum Element {
    Air,
    Earth,
    Fire,
    Water,
}
pub(super) use Element::*;
impl Element {
    pub const ALL: [Self; 4] = [Air, Earth, Fire, Water];
    pub fn name(self) -> &'static str {
        match self {
            Air => "Air",
            Earth => "Earth",
            Fire => "Fire",
            Water => "Water",
        }
    }
    /// The one that it hurts more.
    pub fn beats(self) -> Self {
        match self {
            Air => Water,
            Water => Fire,
            Fire => Earth,
            Earth => Air,
        }
    }
}

/// What a power does besides its damage. Times are in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::listener) enum Does {
    Nothing,
    // To the other pet.
    Stun(u32),
    Freeze(u32),
    Hold(u32),
    Burn(i32, u32),
    Dance(i32, u32),
    Wound(u32),
    Weak(i32, u32),
    Curse(u32),
    Blunder(i32, u32),
    Slow(u32),
    Longer(i32),
    Chill(u32),
    Shove,
    Haunt,
    Doom(u32),
    Spores(i32, u32),
    Rust,
    Toastie,
    Phantom,
    Web,
    Unearthly,
    Both,
    Pierce,
    // To the damage.
    Drain,
    Against(Element, i32),
    Through(i32),
    Random,
    Rainbow,
    Desperate,
    Static,
    Radiation,
    Pollen,
    Cookies,
    Hurl,
    // To oneself.
    Dodge(u32),
    Block(u32),
    Heal(i32),
    HealOther(i32),
    Mend(i32, u32),
    Tongue,
    Rage(i32, u32),
    Luck(i32, u32),
    Shell(i32, u32),
    Quick(u32),
    Ginger(u32),
    Thorns(i32, u32),
    Counter(i32, u32),
    Bounce(u32),
    Soak(u32),
    Rise(u32, i32),
    Slip(u32),
    Surprise(u32),
    Charge,
    Recoil(i32),
    Dizzy(u32),
    Fury(u32),
    MindSwap,
    Weather(Sky),
    // Always.
    Soaring,
    Windspeed,
    Growganoth,
    Ladybug,
    Mammoth,
    Stubborn,
    Duck,
    Dawn,
    Party,
}
use Does::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::listener) enum Sure {
    Plain,
    Unblockable,
    Undodgeable,
    Unstoppable,
}
use Sure::*;

#[derive(Debug, PartialEq)]
pub(in crate::listener) struct Power {
    pub item: u16,
    pub name: &'static str,
    pub element: Element,
    pub hits: i32,
    /// Seconds until it can be used again.
    pub rest: u32,
    pub does: Does,
    pub sure: Sure,
}

impl Power {
    /// It works by itself.
    pub fn always(&self) -> bool {
        matches!(
            self.does,
            Soaring | Windspeed | Growganoth | Ladybug | Mammoth | Stubborn | Duck | Dawn | Party
        )
    }
    /// It is aimed at the other pet, so that it can miss. The others come first in a round.
    pub fn strikes(&self) -> bool {
        let harms = matches!(
            self.does,
            Stun(_)
                | Freeze(_)
                | Hold(_)
                | Burn(..)
                | Dance(..)
                | Wound(_)
                | Weak(..)
                | Curse(_)
                | Blunder(..)
                | Slow(_)
                | Longer(_)
                | Chill(_)
                | Shove
                | Haunt
                | Doom(_)
                | Spores(..)
                | Rust
                | Toastie
                | Web
                | Cookies
                | Hurl
        );
        !self.always() && !matches!(self.does, Surprise(_)) && (self.hits > 0 || harms)
    }
    pub fn blockable(&self) -> bool {
        !matches!(self.sure, Unblockable | Unstoppable)
    }
    pub fn dodgeable(&self) -> bool {
        !matches!(self.sure, Undodgeable | Unstoppable)
    }

    /// One line for players.
    pub fn told(&self) -> String {
        let r = |seconds| match rounds(seconds) {
            1 => "1 round".to_owned(),
            n => format!("{n} rounds"),
        };
        let does = match self.does {
            Nothing => String::new(),
            Stun(s) => format!("stuns for {}", r(s)),
            Freeze(s) => format!("freezes for {}", r(s)),
            Hold(s) => format!("stops swaps for {}", r(s)),
            Burn(n, s) => format!("{} more over {}", n * s as i32, r(s)),
            Dance(n, s) => format!("{} over {}, and stuns", n * s as i32, r(s)),
            Wound(s) => format!("stops healing for {}", r(s)),
            Weak(n, s) => format!("it takes {n}% more for {}", r(s)),
            Curse(s) => format!("it hits 25% less and takes 25% more for {}", r(s)),
            Blunder(n, s) => format!("its powers fail {n}% of the time for {}", r(s)),
            Slow(s) => format!("its powers rest twice as long for {}", r(s)),
            Longer(n) => format!("its resting powers need {} more", r(n as u32)),
            Chill(_) => "its next power rests a round longer".into(),
            Shove => "forces a swap".into(),
            Haunt => "forces a swap, and what ails it stays".into(),
            Doom(s) => format!("knocks out after {}, unless it swaps", r(s)),
            Spores(n, s) => format!("{n} more after {}", r(s)),
            Rust => "it takes 10% more each time, up to 200%".into(),
            Toastie => "burns every other round, again and again".into(),
            Phantom => "it heals most of that again".into(),
            Web => "poison for 20, and no swap".into(),
            Unearthly => "15 more if something ails it, and takes that away".into(),
            Both => "hits both pets".into(),
            Pierce => "a knockout hits the other pet too".into(),
            Drain => "heals as much".into(),
            Against(e, n) => format!("{n}% more against {}", e.name()),
            Through(n) => format!("{n}% more through a shield"),
            Random => "anything from 1 up to that".into(),
            Rainbow => "of any element".into(),
            Desperate => "more, the less life is left".into(),
            Static => "as much again with every use, up to 10 times".into(),
            Radiation => "needs and uses up something good on itself".into(),
            Pollen => "15 more for each good thing on itself, which it uses up".into(),
            Cookies => "throws off what ails it, 10 damage each".into(),
            Hurl => "throws the other pet for half its life at both".into(),
            Dodge(s) => format!("dodges for {}", r(s)),
            Block(s) => format!("blocks for {}", r(s)),
            Heal(n) => format!("heals {n}"),
            HealOther(n) => format!("heals the other pet by {n}"),
            Mend(n, s) => format!("heals {} over {}", n * s as i32, r(s)),
            Tongue => "heals 40, then burns itself for 35".into(),
            Rage(n, s) => format!("{n}% more damage for {}", r(s)),
            Luck(n, s) => format!("{n}% chance of double damage for {}", r(s)),
            Shell(n, s) => format!("takes {n}% less for {}", r(s)),
            Quick(s) => format!("powers rest half as long for {}", r(s)),
            Ginger(s) => format!("25% more damage and quicker for {}", r(s)),
            Thorns(n, s) => format!("{n} damage to attackers for {}", r(s)),
            Counter(n, s) => format!("strikes back for {n}, for {}", r(s)),
            Bounce(s) => format!("attacks bounce back for {}", r(s)),
            Soak(s) => format!("attacks heal it for {}", r(s)),
            Rise(s, n) => format!("comes back with {n}% if it falls within {}", r(s)),
            Slip(s) => format!("lets the other pet jump in when hit, for {}", r(s)),
            Surprise(s) => format!("hits both pets if they swap within {}", r(s)),
            Charge => "the next power hits for 50% more".into(),
            Recoil(n) => format!("{n} to itself"),
            Dizzy(s) => format!("stuns itself for {}", r(s)),
            Fury(_) => "25% more damage for 5 rounds".into(),
            MindSwap => "trades what ails it for what helps the other".into(),
            Weather(sky) => sky.told().into(),
            Soaring => "always dodges a quarter of the attacks".into(),
            Windspeed => "all its powers rest a round less".into(),
            Growganoth => "heals 7 every 5 seconds while it waits".into(),
            Ladybug => "what ails it ends a round sooner".into(),
            Mammoth => "30% more life".into(),
            Stubborn => "always takes 25% less".into(),
            Duck => "shrugs off one bad thing every 15 rounds".into(),
            Dawn => "brings the other pet back once, with 30%".into(),
            Party => "5 damage every 5 seconds while it waits".into(),
        };
        let hits = match (self.hits, self.does) {
            (0, _) | (_, Party | Surprise(_)) => String::new(),
            (n, _) => format!("{n} damage"),
        };
        let sure = match self.sure {
            Plain => "",
            Unblockable => "no shield stops it",
            Undodgeable => "never misses",
            Unstoppable => "nothing stops it",
        };
        let parts: Vec<_> = [hits, does, sure.into()].into_iter().collect();
        let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        if parts.is_empty() {
            // There is one like that, and players love it.
            return "nothing at all".into();
        }
        parts.join(", ")
    }
}

const fn p(
    item: u16,
    name: &'static str,
    element: Element,
    hits: i32,
    rest: u32,
    does: Does,
    sure: Sure,
) -> Power {
    Power {
        item,
        name,
        element,
        hits,
        rest,
        does,
        sure,
    }
}

/// Gems for an item that nobody sells otherwise. What hits hard or always works costs more.
fn price(power: &Power) -> u16 {
    let hits = 3 * power.hits as u16;
    let strong = power.always() || power.rest >= 30 || power.hits == 0;
    let all = 50 + hits + if strong { 50 } else { 0 };
    all.div_ceil(5) * 5
}
/// Everything that makes a pet, with its price.
pub(in crate::listener) fn breeds() -> impl Iterator<Item = (u16, u16)> {
    POWERS.iter().map(|p| (p.item, price(p)))
}

/// Of the item that makes a battle pet.
pub(in crate::listener) fn power(item: u16) -> Option<&'static Power> {
    let at = POWERS.binary_search_by_key(&item, |p| p.item).ok()?;
    Some(&POWERS[at])
}

/// Sorted by item.
#[rustfmt::skip]
pub(super) static POWERS: [Power; 172] = [
    p(870, "Stampede", Earth, 10, 7, Shove, Plain),
    p(876, "Chirp", Air, 9, 5, Nothing, Unblockable),
    p(878, "Wallow", Earth, 0, 10, Heal(20), Plain),
    p(882, "Acrobatics", Air, 0, 10, Dodge(5), Plain),
    p(900, "Fire Breath", Fire, 3, 6, Burn(3, 4), Plain),
    p(910, "Supercharge", Water, 0, 10, Charge, Plain),
    p(1014, "Needles", Earth, 0, 10, Thorns(5, 15), Plain),
    p(1150, "Stun Ray", Air, 10, 10, Stun(3), Plain),
    p(1180, "Possession", Air, 0, 20, Blunder(100, 4), Plain),
    p(1190, "Bad Luck", Water, 0, 30, Curse(8), Plain),
    p(1214, "Black Magic", Water, 10, 10, Blunder(10, 20), Undodgeable),
    p(1232, "Sonic Burst", Air, 9, 5, Nothing, Undodgeable),
    p(1250, "Reanimate", Water, 0, 20, Rise(5, 50), Plain),
    p(1252, "Infect", Water, 0, 20, Burn(6, 7), Plain),
    p(1254, "Disco Fever", Fire, 0, 20, Dance(5, 4), Plain),
    p(1350, "Mammoth Heart", Earth, 0, 0, Mammoth, Plain),
    p(1376, "Soaring", Air, 0, 0, Soaring, Plain),
    p(1378, "Frost Breath", Water, 10, 10, Freeze(2), Plain),
    p(1394, "Maul", Water, 14, 7, Nothing, Plain),
    p(1400, "Punch, Build, Grow", Earth, 8, 6, Block(1), Plain),
    p(1512, "Get Lucky", Earth, 0, 20, Luck(25, 10), Plain),
    p(1540, "Swoop", Air, 15, 10, Dodge(2), Plain),
    p(1552, "Big Sharp Pointy Teeth", Earth, 30, 15, Nothing, Plain),
    p(1576, "Party Breath", Fire, 10, 10, Both, Plain),
    p(1586, "Stubborn", Earth, 0, 0, Stubborn, Plain),
    p(1648, "Rainbow Beam", Earth, 11, 6, Nothing, Unblockable),
    p(1670, "Windspeed", Air, 0, 0, Windspeed, Plain),
    p(1742, "Pounce", Earth, 9, 4, Nothing, Plain),
    p(1760, "Spirit Swap", Fire, 10, 20, Haunt, Plain),
    p(1782, "BURNINATE!", Fire, 40, 40, Nothing, Unstoppable),
    p(1868, "Purple Haze", Fire, 0, 30, Weather(Sky::PurpleHaze), Plain),
    p(1892, "Claws Out", Fire, 0, 15, Counter(35, 4), Plain),
    p(1946, "Ice Laser", Water, 0, 30, Freeze(5), Plain),
    p(1948, "Shock Blast", Air, 18, 10, Stun(1), Plain),
    p(1968, "Doom", Air, 0, 30, Doom(20), Plain),
    p(1974, "Nightmares", Fire, 10, 20, Blunder(50, 6), Plain),
    p(1998, "Life Drain", Fire, 10, 10, Drain, Plain),
    p(2032, "Hairball", Earth, 10, 5, Nothing, Plain),
    p(2066, "Cosmic Barrage", Air, 36, 20, Nothing, Undodgeable),
    p(2212, "Crystal Spikes", Water, 15, 8, Nothing, Unblockable),
    p(2222, "Winter Gift", Water, 0, 15, HealOther(30), Plain),
    p(2224, "Glowing Nose", Fire, 10, 12, Burn(2, 10), Plain),
    p(2240, "Influenza", Water, 0, 15, Burn(2, 25), Plain),
    p(2450, "Diamond Block", Water, 0, 30, Hold(10), Plain),
    p(2494, "Hop", Earth, 0, 3, Nothing, Plain),
    p(2512, "Sugar Rush", Fire, 0, 60, Quick(10), Plain),
    p(2584, "Mud Glob", Earth, 20, 40, Slow(10), Plain),
    p(2702, "Cower", Earth, 0, 15, Block(7), Plain),
    p(2762, "Pineapple Bomb", Air, 18, 9, Nothing, Plain),
    p(2800, "Frosty Slide", Water, 9, 5, Chill(5), Plain),
    p(2854, "Firestorm", Fire, 0, 60, Weather(Sky::Firestorm), Plain),
    p(2986, "Howl", Earth, 0, 30, Rage(25, 30), Plain),
    p(3166, "Regrowth", Water, 0, 20, Mend(4, 10), Plain),
    p(3168, "Corrosion", Water, 6, 4, Rust, Plain),
    p(3216, "Antler Bash", Earth, 22, 12, Nothing, Unblockable),
    p(3238, "That's Cold", Water, 0, 30, Hurl, Plain),
    p(3396, "Enthrall", Air, 10, 20, Hold(6), Plain),
    p(3430, "Lucky Strike", Air, 40, 10, Random, Plain),
    p(3596, "Surprise!", Fire, 25, 22, Surprise(4), Plain),
    p(3632, "Death Ray", Fire, 24, 13, Pierce, Plain),
    p(3634, "Toxic Cloud", Earth, 0, 60, Weather(Sky::ToxicCloud), Plain),
    p(3636, "Toss Cookies", Water, 0, 20, Cookies, Plain),
    p(3638, "Absorb", Fire, 0, 15, Soak(2), Plain),
    p(3640, "Mind Blade", Air, 12, 5, Recoil(4), Plain),
    p(3642, "Stoneform", Earth, 0, 10, Block(5), Plain),
    p(3644, "Face Slap", Air, 12, 5, Fury(20), Plain),
    p(3646, "Weak Spot", Fire, 15, 20, Weak(25, 5), Plain),
    p(3648, "Soothing Mist", Water, 0, 60, Weather(Sky::SoothingMist), Plain),
    p(3678, "Mind Swap", Air, 0, 30, MindSwap, Plain),
    p(3680, "Toasties", Fire, 2, 6, Toastie, Plain),
    p(3686, "Lock Down", Fire, 17, 10, Hold(4), Plain),
    p(3736, "Flaming Tongue", Fire, 0, 15, Tongue, Plain),
    p(3738, "Phantom Pain", Air, 30, 10, Phantom, Plain),
    p(3800, "Charge", Earth, 16, 6, Dizzy(3), Plain),
    p(3886, "Count Sheep", Earth, 0, 40, Weather(Sky::CountSheep), Plain),
    p(3952, "Precision Strike", Fire, 7, 5, Through(25), Unstoppable),
    p(3954, "Critical Strike", Fire, 17, 15, Through(50), Unstoppable),
    p(3956, "Precision Crush", Fire, 25, 19, Through(10), Unstoppable),
    p(3958, "Precision Attack", Fire, 11, 9, Through(17), Unstoppable),
    p(3960, "Dino Dive", Fire, 10, 6, Against(Earth, 50), Plain),
    p(3962, "Dino Slam", Fire, 15, 10, Against(Earth, 100), Plain),
    p(3964, "Dino Chomp", Fire, 18, 10, Against(Earth, 25), Plain),
    p(3966, "Dino Charge", Fire, 14, 8, Against(Earth, 60), Plain),
    p(3968, "Piercing Jaws", Fire, 15, 10, Wound(4), Plain),
    p(3970, "Grinding Jaws", Fire, 3, 20, Wound(30), Plain),
    p(3972, "Crushing Jaws", Fire, 29, 16, Stun(3), Plain),
    p(3974, "Crushing Beak", Fire, 19, 13, Wound(7), Plain),
    p(3976, "Defensive Flurry", Fire, 12, 10, Block(2), Plain),
    p(3978, "Defensive Bash", Fire, 10, 20, Block(7), Plain),
    p(3980, "Defensive Bite", Fire, 22, 18, Block(2), Plain),
    p(3982, "Defensive Gore", Fire, 16, 13, Block(4), Plain),
    p(3984, "Precision Strike", Water, 7, 5, Through(25), Unstoppable),
    p(3986, "Critical Strike", Water, 17, 15, Through(50), Unstoppable),
    p(3988, "Precision Crush", Water, 25, 19, Through(10), Unstoppable),
    p(3990, "Precision Attack", Water, 11, 9, Through(17), Unstoppable),
    p(3992, "Dino Dive", Water, 10, 6, Against(Fire, 50), Plain),
    p(3994, "Dino Slam", Water, 15, 10, Against(Fire, 100), Plain),
    p(3996, "Dino Chomp", Water, 18, 10, Against(Fire, 25), Plain),
    p(3998, "Dino Charge", Water, 14, 8, Against(Fire, 60), Plain),
    p(4000, "Piercing Jaws", Water, 15, 10, Wound(4), Plain),
    p(4002, "Grinding Jaws", Water, 3, 20, Wound(30), Plain),
    p(4004, "Crushing Jaws", Water, 29, 16, Stun(3), Plain),
    p(4006, "Crushing Beak", Water, 19, 13, Wound(7), Plain),
    p(4008, "Defensive Flurry", Water, 12, 10, Block(2), Plain),
    p(4010, "Defensive Bash", Water, 10, 20, Block(7), Plain),
    p(4012, "Defensive Bite", Water, 22, 18, Block(2), Plain),
    p(4014, "Defensive Gore", Water, 16, 13, Block(4), Plain),
    p(4016, "Precision Strike", Earth, 7, 5, Through(25), Unstoppable),
    p(4018, "Critical Strike", Earth, 17, 15, Through(50), Unstoppable),
    p(4020, "Precision Crush", Earth, 25, 19, Through(10), Unstoppable),
    p(4022, "Precision Attack", Earth, 11, 9, Through(17), Unstoppable),
    p(4024, "Dino Dive", Earth, 10, 6, Against(Air, 50), Plain),
    p(4026, "Dino Slam", Earth, 15, 10, Against(Air, 100), Plain),
    p(4028, "Dino Chomp", Earth, 18, 10, Against(Air, 25), Plain),
    p(4030, "Dino Charge", Earth, 14, 8, Against(Air, 60), Plain),
    p(4032, "Piercing Jaws", Earth, 15, 10, Wound(4), Plain),
    p(4034, "Grinding Jaws", Earth, 3, 20, Wound(30), Plain),
    p(4036, "Crushing Jaws", Earth, 29, 16, Stun(3), Plain),
    p(4038, "Crushing Beak", Earth, 19, 13, Wound(7), Plain),
    p(4040, "Defensive Flurry", Earth, 12, 10, Block(2), Plain),
    p(4042, "Defensive Bash", Earth, 10, 20, Block(7), Plain),
    p(4044, "Defensive Bite", Earth, 22, 18, Block(2), Plain),
    p(4046, "Defensive Gore", Earth, 16, 13, Block(4), Plain),
    p(4048, "Precision Strike", Air, 7, 5, Through(25), Unstoppable),
    p(4050, "Critical Strike", Air, 17, 15, Through(50), Unstoppable),
    p(4052, "Precision Crush", Air, 25, 19, Through(10), Unstoppable),
    p(4054, "Precision Attack", Air, 11, 9, Through(17), Unstoppable),
    p(4056, "Dino Dive", Air, 10, 6, Against(Water, 50), Plain),
    p(4058, "Dino Slam", Air, 15, 10, Against(Water, 100), Plain),
    p(4060, "Dino Chomp", Air, 18, 10, Against(Water, 25), Plain),
    p(4062, "Dino Charge", Air, 14, 8, Against(Water, 60), Plain),
    p(4064, "Piercing Jaws", Air, 15, 10, Wound(4), Plain),
    p(4066, "Grinding Jaws", Air, 3, 20, Wound(30), Plain),
    p(4068, "Crushing Jaws", Air, 29, 16, Stun(3), Plain),
    p(4070, "Crushing Beak", Air, 19, 13, Wound(7), Plain),
    p(4072, "Defensive Flurry", Air, 12, 10, Block(2), Plain),
    p(4074, "Defensive Bash", Air, 10, 20, Block(7), Plain),
    p(4076, "Defensive Bite", Air, 22, 18, Block(2), Plain),
    p(4078, "Defensive Gore", Air, 16, 13, Block(4), Plain),
    p(4110, "Pollen Barrage", Earth, 15, 12, Pollen, Plain),
    p(4150, "Gift of Growganoth", Air, 0, 0, Growganoth, Plain),
    p(4252, "Trick Escape", Water, 0, 15, Slip(4), Plain),
    p(4254, "Desperate Bite", Fire, 10, 7, Desperate, Plain),
    p(4294, "Static Charge", Air, 5, 3, Static, Plain),
    p(4332, "Dawn of the Dead", Water, 0, 0, Dawn, Plain),
    p(4362, "Mist Form", Water, 0, 30, Shell(50, 10), Plain),
    p(4374, "Party Foul", Fire, 5, 5, Party, Plain),
    p(4476, "Taste The Rainbow", Air, 16, 8, Rainbow, Plain),
    p(4478, "Bursting Spores", Earth, 10, 10, Spores(15, 6), Plain),
    p(4508, "Unearthly Beam", Earth, 10, 10, Unearthly, Plain),
    p(4510, "Radiation Beam", Fire, 30, 13, Radiation, Plain),
    p(4512, "Mysterious Beam", Water, 10, 15, Shell(50, 4), Plain),
    p(4514, "Draining Beam", Air, 5, 10, Longer(3), Plain),
    p(4528, "Lucky Ladybug", Air, 0, 0, Ladybug, Plain),
    p(4608, "Duck's Back", Water, 0, 0, Duck, Plain),
    p(4664, "Rapid Fire", Fire, 6, 3, Nothing, Plain),
    p(4760, "Spit Mud", Water, 20, 12, Slow(5), Plain),
    p(4770, "Sticky Pineapple Web", Earth, 0, 20, Web, Plain),
    p(4936, "Floaty Bomb", Air, 18, 9, Nothing, Plain),
    p(4938, "Pumped Up", Air, 0, 20, Heal(30), Plain),
    p(4940, "Bouncy Barrier", Air, 0, 11, Bounce(4), Plain),
    p(5002, "Playful Fire", Fire, 15, 8, Luck(10, 5), Plain),
    p(5004, "Playful Wind", Air, 6, 4, Luck(15, 8), Plain),
    p(5006, "Playful Wood", Earth, 5, 15, Luck(30, 4), Plain),
    p(5008, "Playful Water", Water, 10, 6, Luck(20, 4), Plain),
    p(5122, "Self Sacrifice", Air, 0, 20, Slip(4), Plain),
    p(5124, "Draining Roots", Earth, 30, 30, Drain, Plain),
    p(5414, "Ginger Blast", Fire, 0, 30, Ginger(5), Plain),
    p(5480, "Super Slap", Water, 20, 20, Stun(5), Plain),
    p(5540, "Slime Kiss", Fire, 0, 30, Blunder(100, 10), Plain),
    p(5570, "Snappy Jaws", Water, 15, 10, Wound(10), Plain),
    p(5572, "Acid Spit", Fire, 0, 20, Burn(10, 5), Plain),
];
