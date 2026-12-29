//! Walking rules shared by spawn validation, pathfinding and reach checks.
//! Players are two tiles tall, jump three tiles and fall any distance.
use super::{Liquid, TileGrid};
use crate::base::{ComfortError, ComfortResult, Direction, TilePos, Vec2};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

/// Whether a player can stand safely with their feet in `p`.
pub fn standable(grid: &TileGrid, p: TilePos) -> bool {
    let free = |p| {
        grid.get(p)
            .is_some_and(|t| !t.is_solid() && !t.is_hazard() && t.liquid() == Liquid::None)
    };
    let ground = grid.get(p.offset(0, 1));
    free(p) && free(p.offset(0, -1)) && ground.is_some_and(|t| t.is_solid() && !t.is_hazard())
}

/// Standing positions one step, jump or fall away.
pub fn steps(grid: &TileGrid, p: TilePos) -> impl Iterator<Item = TilePos> + '_ {
    [-1, 1].into_iter().flat_map(move |side| {
        // Rise as far as the ceiling allows, then step sideways and drop.
        (0..=3)
            .take_while(move |rise| (1..=*rise).all(|r| !grid.is_solid(p.offset(0, -r - 1))))
            .filter_map(move |rise| {
                let mut q = p.offset(side, -rise);
                if grid.is_solid(q) || grid.is_solid(q.offset(0, -1)) {
                    return None;
                }
                while grid.get(q.offset(0, 1)).is_some_and(|t| !t.is_solid()) {
                    q = q.offset(0, 1);
                }
                standable(grid, q).then_some(q)
            })
    })
}

/// Number of reachable standing positions, counting stops at `enough`.
pub fn reachable(grid: &TileGrid, from: TilePos, enough: usize) -> usize {
    let mut seen = std::collections::BTreeSet::from([from]);
    let mut queue = vec![from];
    let mut next = 0;
    while next < queue.len() && queue.len() < enough {
        let p = queue[next];
        next += 1;
        queue.extend(steps(grid, p).filter(|q| seen.insert(*q)));
    }
    queue.len()
}

/// Shortest walk by number of steps, both ends included. Gives up with an error
/// after examining `limit` positions, so that a hostile map cannot stall a tick.
pub fn find_path(
    grid: &TileGrid,
    from: TilePos,
    to: TilePos,
    limit: usize,
) -> ComfortResult<Option<Vec<TilePos>>> {
    if !standable(grid, from) || !standable(grid, to) {
        return Ok(None);
    }
    // Every step moves exactly one column, so that distance never overestimates.
    let guess = |p: TilePos| p.x.abs_diff(to.x);
    let mut best: BTreeMap<TilePos, (u32, TilePos)> = BTreeMap::from([(from, (0, from))]);
    let mut open = BinaryHeap::from([Reverse((guess(from), 0, from))]);
    let mut examined = 0;
    while let Some(Reverse((_, cost, p))) = open.pop() {
        if p == to {
            let mut path = vec![p];
            let mut at = p;
            while at != from {
                at = best[&at].1;
                path.push(at);
            }
            path.reverse();
            return Ok(Some(path));
        }
        if best[&p].0 < cost {
            continue;
        }
        examined += 1;
        if examined > limit {
            return Err(ComfortError::limit_exceeded("path search limit reached"));
        }
        for q in steps(grid, p) {
            let next = cost + 1;
            if best.get(&q).is_none_or(|(old, _)| next < *old) {
                best.insert(q, (next, p));
                open.push(Reverse((next + guess(q), next, q)));
            }
        }
    }
    Ok(None)
}

/// First solid tile on the way from `a` to `b`, excluding the tile of `b`.
/// Non-finite input counts as blocked immediately.
pub fn first_obstacle(grid: &TileGrid, a: Vec2, b: Vec2) -> Option<TilePos> {
    let (mut p, end) = (a.tile(), b.tile());
    if !a.is_finite() || !b.is_finite() || p.chebyshev(end) > 4096 {
        return Some(p);
    }
    let d = b - a;
    // Distance along the ray to the next vertical and horizontal tile edge.
    let axis = |from: f32, delta: f32, tile: i32| -> (f32, f32) {
        if delta == 0.0 {
            return (f32::INFINITY, f32::INFINITY);
        }
        let edge = tile as f32 + f32::from(delta > 0.0);
        ((edge - from) / delta, 1.0 / delta.abs())
    };
    let (mut tx, step_x) = axis(a.x, d.x, p.x);
    let (mut ty, step_y) = axis(a.y, d.y, p.y);
    for _ in 0..=p.manhattan(end) {
        if p == end {
            return None;
        }
        if grid.is_solid(p) {
            return Some(p);
        }
        if tx < ty {
            p.x += if d.x > 0.0 { 1 } else { -1 };
            tx += step_x;
        } else {
            p.y += if d.y > 0.0 { 1 } else { -1 };
            ty += step_y;
        }
    }
    None
}

/// Whether a tile is within `range` and at least partly visible: its center, or
/// one of its faces that is not covered by a solid neighbour. Testing only the
/// center would hide every surface tile behind the one next to it.
pub fn can_reach(grid: &TileGrid, from: Vec2, target: TilePos, range: f32) -> bool {
    let center = target.center();
    if !from.is_finite() || from.distance(center) > range {
        return false;
    }
    first_obstacle(grid, from, center).is_none()
        || Direction::ALL.into_iter().any(|side| {
            let (dx, dy) = side.delta();
            let face = center + Vec2::new(dx as f32, dy as f32) * 0.51;
            !grid.is_solid(target.step(side)) && first_obstacle(grid, from, face).is_none()
        })
}
