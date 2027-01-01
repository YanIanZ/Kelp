//! What the store of the original game sells, with its prices and the pictures that clients
//! have. A pack is offered only if Kelp knows everything in it. Packs of chance, Growtokens,
//! vouchers and things without an effect in Kelp are left out.
use super::blocks;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Shelf {
    #[default]
    Home,
    Locks,
    Packs,
    Awesome,
    Weather,
}
use Shelf::*;

/// Tab, the names by which clients ask for it, its label and its picture in `btn_shop2`.
pub(super) const TABS: [(Shelf, &str, &str, u8); 5] = [
    (Home, "main", "Home", 0),
    (Locks, "locks", "Locks And Stuff", 1),
    (Packs, "itempack", "Item Packs", 3),
    (Awesome, "bigitems", "Awesome Items", 4),
    (Weather, "weather", "Weather Machines", 5),
];

pub(super) struct Ware {
    pub shelf: Shelf,
    pub key: &'static str,
    pub label: &'static str,
    /// Number of the file with pictures, column and row.
    pub picture: (u8, u8, u8),
    pub cost: u32,
    pub goods: &'static [(u16, u8)],
}
const fn w(
    shelf: Shelf,
    key: &'static str,
    label: &'static str,
    picture: (u8, u8, u8),
    cost: u32,
    goods: &'static [(u16, u8)],
) -> Ware {
    Ware {
        shelf,
        key,
        label,
        picture,
        cost,
        goods,
    }
}

/// Shown at home as well.
const FEATURED: [&str; 9] = [
    "world_lock",
    "small_lock",
    "door_pack",
    "grow_spray",
    "vending_machine",
    "weather_sunny",
    "gang_pack",
    "nyan_hat",
    "red_bicycle",
];

#[rustfmt::skip]
const WARES: [Ware; 79] = [
    w(Locks, "builders_lock", "Builder's Lock", (17, 0, 2), 50000, &[(4994, 1)]),
    w(Locks, "mars_blast", "Mars Blast", (6, 0, 7), 15000, &[(1136, 1)]),
    w(Locks, "undersea_blast", "Undersea Blast", (9, 0, 7), 15000, &[(1532, 1)]),
    w(Locks, "cave_blast", "Cave Blast", (15, 0, 2), 30000, &[(3562, 1)]),
    w(Locks, "treasure_blast", "Treasure Blast", (26, 0, 6), 10000, &[(7588, 1)]),
    w(Locks, "surg_blast", "SurgWorld Blast", (27, 0, 2), 10000, &[(8556, 1), (8554, 1)]),
    w(Weather, "crack_in_reality", "Weather Machine - Crack in Reality", (39, 4, 5), 150000, &[(13004, 1)]),
    w(Locks, "world_lock", "World Lock", (1, 0, 7), 2000, &[(242, 1)]),
    w(Locks, "world_lock_10_pack", "World Lock Pack", (18, 0, 3), 20000, &[(242, 10)]),
    w(Locks, "small_lock", "Small Lock", (1, 1, 3), 50, &[(202, 1)]),
    w(Locks, "big_lock", "Big Lock", (1, 1, 1), 200, &[(204, 1)]),
    w(Locks, "huge_lock", "Huge Lock", (1, 0, 4), 500, &[(206, 1)]),
    w(Locks, "door_pack", "Door And Sign Hello Pack", (1, 0, 3), 15, &[(12, 1), (20, 1)]),
    w(Locks, "door_mover", "Door Mover", (8, 0, 6), 5000, &[(1404, 1)]),
    w(Locks, "vending_machine", "Vending Machine", (13, 0, 6), 8000, &[(2978, 1)]),
    w(Locks, "digivend_machine", "DigiVend Machine", (29, 0, 2), 16000, &[(9268, 1)]),
    w(Locks, "1280", "Birth Certificate", (7, 0, 6), 20000, &[(1280, 1)]),
    w(Locks, "2580", "Change of Address", (12, 0, 6), 20000, &[(2580, 1)]),
    w(Packs, "5seed", "Small Seed Pack", (1, 1, 4), 100, &[(5706, 1)]),
    w(Packs, "ssp_10_pack", "Small Seed Pack Collection", (18, 0, 4), 1000, &[(5706, 10)]),
    w(Packs, "grow_spray", "5-pack of Grow Spray Fertilizer", (1, 0, 6), 200, &[(228, 5)]),
    w(Packs, "deluxe_grow_spray", "Deluxe Grow Spray", (11, 0, 2), 900, &[(1778, 1)]),
    w(Packs, "surg_starter_pack", "Surgery Starter Pack", (39, 1, 0), 5000, &[(1240, 1), (1256, 1), (8558, 5), (1242, 1), (1244, 1), (1246, 1), (1248, 1)]),
    w(Packs, "fishin_pack", "Fishin' Pack", (14, 0, 0), 10000, &[(2912, 1), (2914, 5), (5522, 1), (3044, 1), (3004, 10), (3002, 1)]),
    w(Packs, "arm_guy", "Waving Inflatable Arm Guy", (35, 1, 2), 5000, &[(10758, 1)]),
    w(Packs, "pegasus_chest", "Pegasus Chest", (36, 1, 7), 25000, &[(11036, 1)]),
    w(Packs, "race_pack", "Racing Action Pack", (2, 0, 7), 3500, &[(428, 1), (430, 1), (410, 2), (482, 2), (484, 1), (486, 1), (488, 1), (490, 1), (492, 1), (496, 1)]),
    w(Packs, "music_pack", "Composer's Pack", (3, 0, 0), 5000, &[(412, 20), (420, 20), (414, 20), (426, 20), (422, 5), (424, 5), (418, 5), (416, 5)]),
    w(Packs, "dungeon_pack", "Dungeon Pack", (4, 0, 1), 10000, &[(680, 20), (682, 20), (684, 20), (686, 3), (688, 3), (690, 1), (694, 1), (696, 5), (692, 1)]),
    w(Packs, "fantasy_pack", "Fantasy Pack", (3, 0, 6), 5000, &[(583, 1), (600, 1), (604, 1), (594, 1), (606, 10), (608, 3), (596, 3), (598, 3)]),
    w(Packs, "farm_pack", "Farm Pack", (5, 0, 0), 15000, &[(866, 1), (872, 1), (880, 10), (884, 10), (888, 10), (886, 1), (890, 1), (892, 1), (894, 1), (896, 1), (898, 1)]),
    w(Packs, "science_pack", "Mad Science Kit", (5, 0, 3), 5000, &[(928, 1), (912, 1), (772, 1), (770, 1), (904, 1), (916, 5), (914, 10), (924, 5), (920, 5), (918, 5), (930, 1)]),
    w(Packs, "city_pack", "City Pack", (6, 0, 0), 12000, &[(994, 10), (986, 3), (992, 3), (990, 10), (996, 10), (998, 10), (988, 3), (1004, 10), (1006, 1), (1002, 1), (1008, 1)]),
    w(Packs, "west_pack", "Wild West Pack", (6, 0, 2), 8000, &[(1022, 1), (1030, 1), (1024, 1), (1026, 1), (1028, 1), (1036, 1), (1034, 1), (1032, 1), (1038, 10), (1040, 1), (1042, 5), (1044, 1), (1046, 10), (1048, 1), (1020, 1)]),
    w(Packs, "astro_pack", "Astro Pack", (6, 0, 6), 5000, &[(1148, 1), (1142, 1), (1144, 1), (1146, 1), (1128, 1), (1130, 1), (1154, 6), (1160, 1), (1164, 1), (1162, 1), (1152, 1)]),
    w(Packs, "prehistoric_pack", "Prehistoric Pack", (8, 0, 0), 5000, &[(1330, 1), (1338, 1), (1334, 1), (1332, 1), (1340, 1), (1342, 1), (1322, 10), (1324, 5), (1326, 1), (1328, 3), (1336, 1)]),
    w(Packs, "shop_pack", "Shop Pack", (8, 0, 7), 10000, &[(1422, 4), (1426, 1), (1428, 1), (1432, 1), (1430, 1), (1446, 1), (1434, 1), (1420, 1), (1436, 1)]),
    w(Packs, "home_pack", "Home Pack", (9, 0, 6), 5000, &[(1448, 1), (1450, 4), (1480, 2), (1482, 1), (1472, 1), (1454, 1), (1476, 1), (1478, 1), (1474, 1)]),
    w(Packs, "cinema_pack", "Cinema Pack", (10, 0, 2), 6000, &[(1588, 1), (1592, 1), (1590, 1), (1594, 6), (1598, 6), (1600, 1), (1604, 4), (1606, 6), (1608, 1), (1596, 1)]),
    w(Packs, "rockin_pack", "Rockin' Pack", (11, 0, 0), 9999, &[(1710, 1), (1712, 1), (1714, 1), (1718, 1), (1732, 1), (1722, 1), (1720, 1), (1724, 1), (1728, 6), (1730, 6), (1726, 6)]),
    w(Packs, "steampack", "Steampack", (14, 0, 6), 20000, &[(3260, 10), (3270, 2), (3282, 2), (3284, 2), (3280, 2), (3292, 1)]),
    w(Packs, "paleo_kit", "Paleontologist's Kit", (16, 0, 0), 20000, &[(4132, 5), (3932, 1), (3934, 1), (4128, 1), (3938, 1)]),
    w(Packs, "gang_pack", "Gangland Style", (2, 0, 6), 5000, &[(462, 1), (464, 1), (466, 1), (468, 1), (474, 1), (476, 1), (470, 1), (472, 1), (480, 1), (478, 10)]),
    w(Packs, "zombie_pack", "Zombie Defense Pack", (4, 0, 4), 10000, &[(768, 1), (790, 1), (788, 1), (774, 3), (786, 1), (782, 1), (776, 3), (780, 3), (784, 3), (764, 1)]),
    w(Packs, "boo_pack", "B.O.O. Training Pack", (15, 0, 4), 10000, &[(3710, 1), (3716, 1), (3714, 1), (3720, 10)]),
    w(Packs, "ectojuicer", "EctoJuicer", (20, 0, 0), 30000, &[(6096, 1)]),
    w(Packs, "chemsynth", "Chemsynth Pack", (16, 0, 4), 10000, &[(4430, 1), (4432, 10), (4436, 1), (4438, 1), (4440, 1), (4434, 1), (4442, 1)]),
    w(Awesome, "12474", "Infernal Shades", (38, 0, 7), 25000, &[(12474, 1)]),
    w(Awesome, "12476", "Tidal Shades", (38, 1, 7), 25000, &[(12476, 1)]),
    w(Awesome, "12478", "Verdant Shades", (38, 2, 7), 25000, &[(12478, 1)]),
    w(Awesome, "transmutabooth", "Transmutabooth", (27, 0, 7), 25000, &[(9170, 1)]),
    w(Awesome, "nyan_hat", "Turtle Hat", (3, 0, 2), 25000, &[(574, 1)]),
    w(Awesome, "tiny_horsie", "Tiny Horsie", (3, 0, 5), 25000, &[(592, 1)]),
    w(Awesome, "star_ship", "Pleiadian Star Ship", (4, 0, 3), 25000, &[(760, 1)]),
    w(Awesome, "dragon_hand", "Dragon Hand", (5, 0, 1), 50000, &[(900, 1)]),
    w(Awesome, "corvette", "Little Red Corvette", (6, 0, 1), 25000, &[(766, 1)]),
    w(Awesome, "stick_horse", "Stick Horse", (6, 0, 3), 25000, &[(1012, 1)]),
    w(Awesome, "ambulance", "Ambulance", (7, 0, 3), 25000, &[(1272, 1)]),
    w(Awesome, "raptor", "Riding Raptor", (7, 0, 7), 25000, &[(1320, 1)]),
    w(Awesome, "owl", "Mid-Pacific Owl", (10, 0, 1), 30000, &[(1540, 1)]),
    w(Awesome, "unicorn", "Unicorn Garland", (10, 0, 4), 50000, &[(1648, 1)]),
    w(Awesome, "starboard", "StarBoard", (11, 0, 1), 30000, &[(1740, 1)]),
    w(Awesome, "motorcycle", "Growley Motorcycle", (11, 0, 6), 50000, &[(1950, 1)]),
    w(Awesome, "monkey_on_back", "Monkey On Your Back", (13, 0, 2), 50000, &[(2900, 1)]),
    w(Awesome, "carrot_sword", "Carrot Sword", (13, 0, 3), 15000, &[(2908, 1)]),
    w(Awesome, "red_bicycle", "Red Bicycle", (13, 0, 5), 30000, &[(2974, 1)]),
    w(Awesome, "fire_truck", "Fire Truck", (14, 0, 2), 50000, &[(3068, 1)]),
    w(Awesome, "pet_slime", "Pet Slime", (14, 0, 4), 100000, &[(3166, 1)]),
    w(Awesome, "dabstep_shoes", "Dabstep Low Top Sneakers", (21, 0, 2), 30000, &[(6780, 1)]),
    w(Weather, "weather_sunny", "Weather Machine - Sunny", (5, 0, 5), 1000, &[(932, 1)]),
    w(Weather, "weather_night", "Weather Machine - Night", (5, 0, 6), 10000, &[(934, 1)]),
    w(Weather, "weather_arid", "Weather Machine - Arid", (5, 0, 7), 10000, &[(946, 1)]),
    w(Weather, "weather_rainy", "Weather Machine - Rainy City", (6, 0, 5), 10000, &[(984, 1)]),
    w(Weather, "weather_warp", "Weather Machine - Warp Speed", (11, 0, 3), 10000, &[(1750, 1)]),
    w(Weather, "weather_stuff", "Weather Machine - Stuff", (15, 0, 6), 50000, &[(3832, 1)]),
    w(Weather, "weather_backgd", "Weather Machine - Background", (17, 0, 1), 150000, &[(5000, 1)]),
    w(Weather, "digital_rain_weather", "Weather Machine - Digital Rain", (22, 0, 6), 30000, &[(6854, 1)]),
    w(Weather, "snowy", "Snowy", (8, 0, 2), 10000, &[(1364, 1)]),
    w(Weather, "valentines_weather", "Valentine's", (18, 0, 5), 10000, &[(5654, 1)]),
];

impl Ware {
    fn is_known(&self) -> bool {
        let raw = |id: u16| u32::from(id);
        self.goods.iter().all(|(id, _)| blocks::exists(raw(*id)))
    }
    pub fn file(&self) -> String {
        let number = match self.picture.0 {
            1 => String::new(),
            n => n.to_string(),
        };
        format!("interface/large/store_buttons/store_buttons{number}.rttex")
    }
}

pub(super) fn on(shelf: Shelf) -> impl Iterator<Item = &'static Ware> {
    let shown = move |w: &&Ware| match shelf {
        Home => FEATURED.contains(&w.key),
        other => w.shelf == other,
    };
    WARES.iter().filter(shown).filter(|w| w.is_known())
}
/// Everything in any pack.
pub(super) fn ids() -> BTreeSet<u16> {
    WARES.iter().flat_map(|w| w.goods).map(|g| g.0).collect()
}
/// What the store takes for one of these, so that no other page sells it for less.
pub(super) fn price(raw: u16) -> Option<u32> {
    let alone = WARES.iter().find(|w| w.goods == [(raw, 1)]);
    alone.map(|w| w.cost)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wares_are_sane() {
        let keys: BTreeSet<_> = WARES.iter().map(|w| w.key).collect();
        assert_eq!(keys.len(), WARES.len());
        assert!(FEATURED.iter().all(|k| keys.contains(k)));
        for w in &WARES {
            assert!(w.cost > 0 && w.shelf != Home && w.goods.len() <= super::super::shop::KINDS);
            assert!(w.goods.iter().all(|(id, n)| *id > 0 && *n > 0 && *n <= 200));
            let ids: BTreeSet<_> = w.goods.iter().map(|g| g.0).collect();
            assert_eq!(ids.len(), w.goods.len(), "{}", w.key);
            assert!(w
                .key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_'));
            assert!(!w.label.contains(['|', '`', '\n']));
        }
        assert_eq!(price(2978), Some(8000));
        assert_eq!(price(2), None);
    }
}
