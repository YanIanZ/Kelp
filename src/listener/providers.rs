//! Animals and machines that give something again and again. Like a tree, one is a tile with the
//! time of its last harvest, so it needs no timer and works while the server is down.

/// What clients know about it is in the item file. The rest is from Wureta.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Provider {
    pub id: u16,
    pub price: u16,
    /// Seconds from one harvest to the next, if the item file does not say less.
    pub seconds: u32,
    /// One of these, and at most how many. Listed more often means given more often.
    pub goods: &'static [(u16, u32)],
}
const HOURS: u32 = 3600;
/// Harvests that wait for a player who is away.
pub(super) const WAITING: u32 = 3;

/// In the order of the item file.
#[rustfmt::skip]
pub(super) const PROVIDERS: [Provider; 8] = [
    Provider { id: 866, price: 120, seconds: 6 * HOURS, goods: &[(868, 2)] },
    Provider { id: 872, price: 80, seconds: 6 * HOURS, goods: &[(874, 2)] },
    Provider { id: 928, price: 150, seconds: 4 * HOURS, goods: &[
        (914, 1), (914, 1), (914, 1), (914, 1), (914, 1), (916, 1), (916, 1), (916, 1), (916, 1),
        (918, 1), (918, 1), (918, 1), (924, 1), (924, 1), (924, 1), (920, 1), (920, 1),
    ] },
    Provider { id: 1044, price: 120, seconds: 6 * HOURS, goods: &[(868, 2)] },
    Provider { id: 1632, price: 100, seconds: 6 * HOURS, goods: &[(1634, 1)] },
    Provider { id: 2798, price: 100, seconds: 6 * HOURS, goods: &[(822, 2)] },
    Provider { id: 3888, price: 120, seconds: 6 * HOURS, goods: &[(3890, 3)] },
    Provider { id: 5116, price: 100, seconds: 6 * HOURS, goods: &[(5114, 1)] },
];

pub(super) fn find(raw: u32) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| u32::from(p.id) == raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_and_everything_gives_something() {
        assert!(PROVIDERS.windows(2).all(|w| w[0].id < w[1].id));
        for p in &PROVIDERS {
            assert!(!p.goods.is_empty() && p.goods.iter().all(|g| g.1 > 0 && g.0 % 2 == 0));
            // What it gives is no provider, and it costs more than the gems that one can leave.
            assert!(p.goods.iter().all(|g| find(g.0.into()).is_none()) && p.price > 50);
        }
    }
}
