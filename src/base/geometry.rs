//! Tile and world coordinates. World units are tiles, matching Comfort.
use super::{ComfortError, ComfortResult};
use comfort::prelude::Aabb2D;
use serde::{Deserialize, Serialize};

/// Signed so that neighbour arithmetic cannot wrap. Grids perform bounds checks.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct TilePos {
    pub y: i32,
    pub x: i32,
}

impl TilePos {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { y, x }
    }
    pub const fn offset(self, dx: i32, dy: i32) -> Self {
        Self::new(self.x.saturating_add(dx), self.y.saturating_add(dy))
    }
    pub fn step(self, direction: Direction) -> Self {
        let (dx, dy) = direction.delta();
        self.offset(dx, dy)
    }
    pub fn neighbors(self) -> [Self; 4] {
        Direction::ALL.map(|d| self.step(d))
    }
    pub fn manhattan(self, other: Self) -> u32 {
        self.x
            .abs_diff(other.x)
            .saturating_add(self.y.abs_diff(other.y))
    }
    pub fn chebyshev(self, other: Self) -> u32 {
        self.x.abs_diff(other.x).max(self.y.abs_diff(other.y))
    }
    pub fn distance_squared(self, other: Self) -> u64 {
        let (dx, dy) = (
            u64::from(self.x.abs_diff(other.x)),
            u64::from(self.y.abs_diff(other.y)),
        );
        (dx * dx).saturating_add(dy * dy)
    }
    pub fn center(self) -> Vec2 {
        Vec2::new(self.x as f32 + 0.5, self.y as f32 + 0.5)
    }
}

/// Y grows downwards, as on the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    Up,
    Right,
    Down,
    Left,
}

impl Direction {
    pub const ALL: [Self; 4] = [Self::Up, Self::Right, Self::Down, Self::Left];
    pub const fn delta(self) -> (i32, i32) {
        match self {
            Self::Up => (0, -1),
            Self::Right => (1, 0),
            Self::Down => (0, 1),
            Self::Left => (-1, 0),
        }
    }
    pub const fn opposite(self) -> Self {
        match self {
            Self::Up => Self::Down,
            Self::Right => Self::Left,
            Self::Down => Self::Up,
            Self::Left => Self::Right,
        }
    }
}

/// Non-empty size with an area that always fits in `u32`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "(u16, u16)", into = "(u16, u16)")]
pub struct Dimensions {
    width: u16,
    height: u16,
}

impl Dimensions {
    pub fn new(width: u16, height: u16) -> ComfortResult<Self> {
        if width == 0 || height == 0 {
            return Err(ComfortError::validation("dimensions must be nonzero"));
        }
        Ok(Self { width, height })
    }
    pub const fn width(self) -> u16 {
        self.width
    }
    pub const fn height(self) -> u16 {
        self.height
    }
    pub const fn area(self) -> u32 {
        self.width as u32 * self.height as u32
    }
    pub const fn contains(self, p: TilePos) -> bool {
        p.x >= 0 && p.y >= 0 && p.x < self.width as i32 && p.y < self.height as i32
    }
    pub const fn rect(self) -> TileRect {
        TileRect::new(TilePos::new(0, 0), self.width as u32, self.height as u32)
    }
}
impl TryFrom<(u16, u16)> for Dimensions {
    type Error = ComfortError;
    fn try_from((w, h): (u16, u16)) -> ComfortResult<Self> {
        Self::new(w, h)
    }
}
impl From<Dimensions> for (u16, u16) {
    fn from(d: Dimensions) -> Self {
        (d.width, d.height)
    }
}

/// Half-open rectangle of tiles. May be empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TileRect {
    pub min: TilePos,
    pub width: u32,
    pub height: u32,
}

impl TileRect {
    pub const fn new(min: TilePos, width: u32, height: u32) -> Self {
        Self { min, width, height }
    }
    /// Smallest rectangle containing both corners, in any order.
    pub fn from_corners(a: TilePos, b: TilePos) -> Self {
        Self::new(
            TilePos::new(a.x.min(b.x), a.y.min(b.y)),
            a.x.abs_diff(b.x).saturating_add(1),
            a.y.abs_diff(b.y).saturating_add(1),
        )
    }
    fn right(&self) -> i64 {
        i64::from(self.min.x) + i64::from(self.width)
    }
    fn bottom(&self) -> i64 {
        i64::from(self.min.y) + i64::from(self.height)
    }
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
    pub const fn area(&self) -> u64 {
        self.width as u64 * self.height as u64
    }
    pub fn contains(&self, p: TilePos) -> bool {
        p.x >= self.min.x
            && p.y >= self.min.y
            && i64::from(p.x) < self.right()
            && i64::from(p.y) < self.bottom()
    }
    pub fn intersection(&self, other: &Self) -> Self {
        let min = TilePos::new(self.min.x.max(other.min.x), self.min.y.max(other.min.y));
        let w = self.right().min(other.right()) - i64::from(min.x);
        let h = self.bottom().min(other.bottom()) - i64::from(min.y);
        Self::new(min, w.max(0) as u32, h.max(0) as u32)
    }
    pub fn intersects(&self, other: &Self) -> bool {
        !self.intersection(other).is_empty()
    }
    pub fn inflate(&self, by: u32) -> Self {
        let d = i32::try_from(by).unwrap_or(i32::MAX);
        let extra = by.saturating_mul(2);
        Self::new(
            self.min.offset(-d, -d),
            self.width.saturating_add(extra),
            self.height.saturating_add(extra),
        )
    }
    /// Row-major iteration.
    pub fn iter(self) -> impl Iterator<Item = TilePos> {
        (0..self.height as i32)
            .flat_map(move |y| (0..self.width as i32).map(move |x| self.min.offset(x, y)))
    }
}

/// Continuous position, velocity or force in tiles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
    pub fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y
    }
    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }
    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }
    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(lerp(self.x, other.x, t), lerp(self.y, other.y, t))
    }
    pub fn clamp_length(self, max: f32) -> Self {
        let length = self.length();
        if length > max && length > 0.0 {
            self * (max / length)
        } else {
            self
        }
    }
    pub fn tile(self) -> TilePos {
        TilePos::new(self.x.floor() as i32, self.y.floor() as i32)
    }
}
impl std::ops::Add for Vec2 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
}
impl std::ops::Sub for Vec2 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
}
impl std::ops::Mul<f32> for Vec2 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k)
    }
}

/// Interpolates with `t` clamped to 0..=1.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

/// Operations on Comfort's bounding box.
pub trait Bounds {
    fn center(&self) -> Vec2;
    fn overlaps(&self, other: &Self) -> bool;
    fn contains_point(&self, p: Vec2) -> bool;
    /// Every tile touched by the box.
    fn tiles(&self) -> TileRect;
}
impl Bounds for Aabb2D {
    fn center(&self) -> Vec2 {
        Vec2::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
    fn overlaps(&self, o: &Self) -> bool {
        self.x < o.x + o.width
            && o.x < self.x + self.width
            && self.y < o.y + o.height
            && o.y < self.y + self.height
    }
    fn contains_point(&self, p: Vec2) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.x + self.width && p.y < self.y + self.height
    }
    fn tiles(&self) -> TileRect {
        let end = |v: f32| (v.ceil() as i32).saturating_sub(1);
        let a = Vec2::new(self.x, self.y).tile();
        let b = TilePos::new(end(self.x + self.width), end(self.y + self.height));
        TileRect::from_corners(a, TilePos::new(b.x.max(a.x), b.y.max(a.y)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_handle_edges_without_overflow() {
        let a = TileRect::from_corners(TilePos::new(3, 4), TilePos::new(1, 2));
        assert_eq!((a.min, a.area()), (TilePos::new(1, 2), 9));
        assert!(a.contains(TilePos::new(3, 4)) && !a.contains(TilePos::new(4, 4)));
        assert_eq!(a.iter().count(), 9);
        let far = TileRect::new(TilePos::new(i32::MAX - 1, 0), u32::MAX, 5);
        assert!(!a.intersects(&far) && far.contains(TilePos::new(i32::MAX, 1)));
        assert!(a.inflate(1).contains(TilePos::new(0, 1)));
        assert!(a
            .intersection(&TileRect::new(TilePos::new(9, 9), 1, 1))
            .is_empty());
    }

    #[test]
    fn boxes_touch_only_tiles_they_cover() {
        let b = Aabb2D::new(1.0, 2.0, 1.0, 1.0).unwrap();
        assert_eq!(b.tiles(), TileRect::new(TilePos::new(1, 2), 1, 1));
        let b = Aabb2D::new(1.5, 2.0, 1.0, 2.0).unwrap();
        assert_eq!(b.tiles(), TileRect::new(TilePos::new(1, 2), 2, 2));
        assert!(!b.overlaps(&Aabb2D::new(2.5, 2.0, 1.0, 1.0).unwrap()));
    }

    #[test]
    fn dimensions_validate_on_deserialize() {
        assert!(serde_json::from_str::<Dimensions>("[0,5]").is_err());
        let d: Dimensions = serde_json::from_str("[100,60]").unwrap();
        assert_eq!(d.area(), 6000);
        assert!(!d.contains(TilePos::new(-1, 0)));
        assert_eq!(Vec2::new(-0.5, 1.5).tile(), TilePos::new(-1, 1));
        assert!((Vec2::new(30.0, 40.0).clamp_length(5.0).length() - 5.0).abs() < 1e-4);
    }
}
