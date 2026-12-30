//! What clothes let a player do. Clients jump and run by themselves with the numbers that they
//! get. How far a punch reaches and what it does to a block is decided here.
use crate::inventory::Outfit;
use Ability::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ability {
    /// Another jump in the air.
    Wings,
    HighJump,
    Fast,
    Slow,
    /// Pushes others further away.
    Fury,
    Digs,
    /// Punches so many tiles further.
    Far(u8),
    /// Further as well, but weaker, and it pulls others closer.
    Beam,
    /// A dark skin.
    Shadow,
}
impl Ability {
    const fn text(self) -> &'static str {
        match self {
            Wings => "double jump",
            HighJump => "high jump",
            Fast => "speedy",
            Slow => "slow",
            Fury => "strong punch",
            Digs => "enhanced digging",
            Far(_) => "long punch",
            Beam => "long but weak punch",
            Shadow => "ninja stealth",
        }
    }
}

/// Clothes that players can get, by item. Some do two things.
#[rustfmt::skip]
const ABILITIES: [(u16, Ability); 57] = [
    (96, Fury), (98, Digs), (138, Beam), (156, Wings), (160, HighJump), (290, Shadow), (496, Fast),
    (590, Slow), (678, Wings), (734, Digs), (802, Fury), (804, Fury), (806, Fury), (808, Fury),
    (812, Fury), (818, Wings), (1140, HighJump), (1166, Wings), (1330, Fury), (1542, Far(2)),
    (1672, Wings), (1708, Digs), (1762, HighJump), (2048, Fast), (2050, HighJump), (2064, Fast),
    (2158, Wings), (2160, Wings), (2162, Wings), (2164, Wings), (2212, Fury), (2212, Digs),
    (2230, Fast), (2254, Wings), (2256, Wings), (2258, Wings), (2260, Wings), (2262, Wings),
    (2264, Wings), (2574, Fast), (3104, Wings), (3112, Wings), (3162, Fury), (3650, Fast),
    (3652, Fast), (3654, Fast), (3656, Fast), (3658, Fast), (3660, Fast), (3662, Fast),
    (3664, Fast), (3666, Fast), (3932, Digs), (3934, Digs), (6334, Wings), (11118, Digs),
    (11118, Fury),
];

/// What clients draw for a punch with it.
#[rustfmt::skip]
const PICTURES: [(u16, u8); 29] = [
    (138, 1), (472, 3), (594, 4), (910, 7), (1250, 7), (1542, 15), (1748, 19), (1946, 25),
    (1960, 28), (1980, 30), (2066, 31), (2212, 32), (2266, 35), (3066, 57), (3160, 29), (3162, 29),
    (3206, 29), (3466, 29), (3578, 19), (3588, 29), (3716, 69), (3932, 29), (3934, 29), (4474, 72),
    (4508, 12), (4510, 12), (4512, 12), (4514, 12), (11118, 218),
];

/// Damage of a punch in the unit of the item file: an ordinary one, digging, and a beam.
const PUNCH: u8 = super::blocks::PUNCH;
const DIG: u8 = 9;
const WEAK: u8 = 4;

/// Everything that an outfit does together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Abilities {
    pub wings: bool,
    pub gravity: f32,
    pub speed: f32,
    /// How far a punch pushes others.
    pub force: f32,
    /// Tiles that a punch reaches further.
    pub far: u8,
    pub damage: u8,
    pub picture: u8,
    pub shadow: bool,
}

fn abilities(raw: u16) -> impl Iterator<Item = Ability> {
    let all = ABILITIES.iter().filter(move |a| a.0 == raw);
    all.map(|a| a.1)
}

pub(crate) fn of(outfit: &Outfit) -> Abilities {
    let has = |wanted: Ability| {
        outfit
            .iter()
            .any(|raw| abilities(*raw).any(|a| a == wanted))
    };
    let far = outfit.iter().flat_map(|raw| abilities(*raw));
    let far = far.map(|a| match a {
        Far(tiles) => tiles,
        Beam => 1,
        _ => 0,
    });
    let picture = |raw: &u16| PICTURES.iter().find(|p| p.0 == *raw).map(|p| p.1);
    // What is in the hand goes first.
    let drawn = [5, 4, 6].iter().find_map(|slot| picture(&outfit[*slot]));
    Abilities {
        wings: has(Wings),
        gravity: if has(HighJump) { 700. } else { 1000. },
        speed: match (has(Slow), has(Fast)) {
            (true, _) => 150.,
            (_, true) => 320.,
            _ => 250.,
        },
        force: match (has(Beam), has(Fury)) {
            (true, _) => -300.,
            (_, true) => 500.,
            _ => 200.,
        },
        far: far.max().unwrap_or(0),
        damage: match (has(Beam), has(Digs)) {
            (true, _) => WEAK,
            (_, true) => DIG,
            _ => PUNCH,
        },
        picture: drawn.unwrap_or(0),
        shadow: has(Shadow),
    }
}

/// What an item does when it is worn, for the store and the wardrobe. Empty for most.
pub(super) fn told(raw: u16) -> String {
    let all: Vec<_> = abilities(raw).map(Ability::text).collect();
    all.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_are_sorted_and_everything_does_something() {
        assert!(ABILITIES
            .windows(2)
            .all(|w| w[0].0 <= w[1].0 && w[0] != w[1]));
        assert!(PICTURES.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(ABILITIES.iter().all(|a| !told(a.0).is_empty()));
        assert_eq!(
            (told(2212).as_str(), told(48).as_str()),
            ("strong punch, enhanced digging", "")
        );
    }

    #[test]
    fn an_outfit_adds_up_and_curses_win() {
        let plain = of(&Outfit::default());
        assert_eq!(
            (plain.speed, plain.gravity, plain.force),
            (250., 1000., 200.)
        );
        assert_eq!((plain.damage, plain.far, plain.picture), (6, 0, 0));
        assert!(!plain.wings && !plain.shadow);
        // Hair, shirt, pants, feet, face, hand, back, mask, neck.
        let all = of(&[290, 0, 0, 496, 0, 98, 156, 0, 0]);
        assert!(all.wings && all.shadow);
        assert_eq!((all.speed, all.damage, all.far), (320., 9, 0));
        let all = of(&[590, 0, 0, 496, 138, 1542, 160, 0, 0]);
        assert_eq!((all.speed, all.gravity, all.force), (150., 700., -300.));
        assert_eq!((all.far, all.damage, all.picture), (2, 4, 15));
    }
}
