use crate::base::{TilePos, TileRect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Point(TilePos),
    Line(TilePos, TilePos),
    Rectangle {
        rect: TileRect,
        filled: bool,
    },
    /// Line with round ends, `radius` tiles to each side.
    Stroke {
        from: TilePos,
        to: TilePos,
        radius: u16,
    },
    /// Filled triangle including its edges.
    Triangle(TilePos, TilePos, TilePos),
    /// Tiles at most `radius` steps from the center.
    Diamond {
        center: TilePos,
        radius: u16,
        filled: bool,
    },
    /// Filled or outlined ellipse inscribed in `rect`. A square gives a circle.
    Ellipse {
        rect: TileRect,
        filled: bool,
    },
}

impl Shape {
    pub fn circle(center: TilePos, radius: u16, filled: bool) -> Self {
        let rect = TileRect::new(center, 1, 1).inflate(u32::from(radius));
        Self::Ellipse { rect, filled }
    }
    /// Covered tiles within `bounds`.
    pub fn tiles(self, bounds: TileRect) -> Box<dyn Iterator<Item = TilePos>> {
        match self {
            Self::Point(p) => Box::new(std::iter::once(p).filter(move |p| bounds.contains(*p))),
            Self::Line(a, b) => Box::new(line(a, b).filter(move |p| bounds.contains(*p))),
            Self::Stroke { from, to, radius } => {
                let area = TileRect::from_corners(from, to)
                    .inflate(u32::from(radius))
                    .intersection(&bounds);
                Box::new(
                    area.iter()
                        .filter(move |p| near_segment(*p, from, to, radius)),
                )
            }
            Self::Triangle(a, b, c) => {
                let rect = TileRect::from_corners(a, b);
                let min = TilePos::new(rect.min.x.min(c.x), rect.min.y.min(c.y));
                let max = TilePos::new(a.x.max(b.x).max(c.x), a.y.max(b.y).max(c.y));
                let area = TileRect::from_corners(min, max).intersection(&bounds);
                Box::new(area.iter().filter(move |p| {
                    let sides = [cross(a, b, *p), cross(b, c, *p), cross(c, a, *p)];
                    sides.iter().all(|s| *s >= 0) || sides.iter().all(|s| *s <= 0)
                }))
            }
            Self::Diamond {
                center,
                radius,
                filled,
            } => {
                let radius = u32::from(radius);
                let area = TileRect::new(center, 1, 1)
                    .inflate(radius)
                    .intersection(&bounds);
                Box::new(area.iter().filter(move |p| {
                    let d = p.manhattan(center);
                    d == radius || (filled && d < radius)
                }))
            }
            Self::Rectangle { rect, filled } => {
                let inner = TileRect::new(
                    rect.min.offset(1, 1),
                    rect.width.saturating_sub(2),
                    rect.height.saturating_sub(2),
                );
                Box::new(
                    rect.intersection(&bounds)
                        .iter()
                        .filter(move |p| filled || !inner.contains(*p)),
                )
            }
            Self::Ellipse { rect, filled } => {
                let inside = move |p: TilePos| {
                    // Compare doubled distances from the center to stay in integers.
                    let (w, h) = (i128::from(rect.width), i128::from(rect.height));
                    let dx = 2 * (i128::from(p.x) - i128::from(rect.min.x)) + 1 - w;
                    let dy = 2 * (i128::from(p.y) - i128::from(rect.min.y)) + 1 - h;
                    dx * dx * h * h + dy * dy * w * w <= w * w * h * h
                };
                Box::new(rect.intersection(&bounds).iter().filter(move |p| {
                    inside(*p) && (filled || p.neighbors().into_iter().any(|n| !inside(n)))
                }))
            }
        }
    }
}

/// Twice the signed area of the triangle `a`, `b`, `p`.
fn cross(a: TilePos, b: TilePos, p: TilePos) -> i128 {
    let d = |to: i32, from: i32| i128::from(to) - i128::from(from);
    d(b.x, a.x) * d(p.y, a.y) - d(b.y, a.y) * d(p.x, a.x)
}

/// Whether `p` is within `radius` of the segment, in exact integer arithmetic.
fn near_segment(p: TilePos, a: TilePos, b: TilePos, radius: u16) -> bool {
    let d = |to: i32, from: i32| i128::from(to) - i128::from(from);
    let (dx, dy) = (d(b.x, a.x), d(b.y, a.y));
    let length = dx * dx + dy * dy;
    let along = d(p.x, a.x) * dx + d(p.y, a.y) * dy;
    let limit = i128::from(radius) * i128::from(radius);
    let to = |q: TilePos| d(p.x, q.x).pow(2) + d(p.y, q.y).pow(2);
    if along <= 0 {
        to(a) <= limit
    } else if along >= length {
        to(b) <= limit
    } else {
        cross(a, b, p).pow(2) <= limit * length
    }
}

/// Bresenham. Lines longer than the coordinate range of any world are cut off.
fn line(a: TilePos, b: TilePos) -> impl Iterator<Item = TilePos> {
    let (dx, dy) = (i64::from(a.x.abs_diff(b.x)), -i64::from(a.y.abs_diff(b.y)));
    let (sx, sy) = (
        b.x.saturating_sub(a.x).signum(),
        b.y.saturating_sub(a.y).signum(),
    );
    let mut error = dx + dy;
    let mut next = Some(a);
    std::iter::from_fn(move || {
        let p = next?;
        next = (p != b).then(|| {
            let mut q = p;
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                q.x += sx;
            }
            if twice <= dx {
                error += dx;
                q.y += sy;
            }
            q
        });
        Some(p)
    })
    .take(200_000)
}
