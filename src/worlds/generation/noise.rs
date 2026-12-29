//! Seeded noise built only from operations that IEEE 754 defines exactly, so
//! results are identical on every platform. No trigonometry or `powf`.
use crate::base::Seed;

fn smooth(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn unit(v: u64) -> f32 {
    (v >> 40) as f32 / (1u32 << 24) as f32
}

/// Dot product with one of eight gradients.
fn gradient(hash: u64, x: f32, y: f32) -> f32 {
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    match hash >> 61 {
        0 => x,
        1 => -x,
        2 => y,
        3 => -y,
        4 => (x + y) * D,
        5 => (x - y) * D,
        6 => (y - x) * D,
        _ => (-x - y) * D,
    }
}

/// Interpolated random values in -1..=1.
pub fn value(seed: Seed, x: f32, y: f32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let (u, v) = (smooth(x - fx), smooth(y - fy));
    let at = |dx, dy| unit(seed.at(ix.wrapping_add(dx), iy.wrapping_add(dy)));
    mix(mix(at(0, 0), at(1, 0), u), mix(at(0, 1), at(1, 1), u), v) * 2.0 - 1.0
}

/// Perlin-style gradient noise, about -1..=1.
pub fn perlin(seed: Seed, x: f32, y: f32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let (dx, dy) = (x - fx, y - fy);
    let at = |i: i32, j: i32| {
        gradient(
            seed.at(ix.wrapping_add(i), iy.wrapping_add(j)),
            dx - i as f32,
            dy - j as f32,
        )
    };
    let (u, v) = (smooth(dx), smooth(dy));
    (mix(mix(at(0, 0), at(1, 0), u), mix(at(0, 1), at(1, 1), u), v) * 1.41).clamp(-1.0, 1.0)
}

/// Gradient noise on a triangular lattice. Fewer axis-aligned artifacts.
pub fn simplex(seed: Seed, x: f32, y: f32) -> f32 {
    const SKEW: f32 = 0.366_025_4;
    const UNSKEW: f32 = 0.211_324_87;
    let s = (x + y) * SKEW;
    let (i, j) = ((x + s).floor(), (y + s).floor());
    let t = (i + j) * UNSKEW;
    let (x0, y0) = (x - (i - t), y - (j - t));
    let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
    let corner = |di: i32, dj: i32| {
        let shift = (di + dj) as f32 * UNSKEW;
        let (dx, dy) = (x0 - di as f32 + shift, y0 - dj as f32 + shift);
        let falloff = 0.5 - dx * dx - dy * dy;
        if falloff <= 0.0 {
            return 0.0;
        }
        let hash = seed.at((i as i32).wrapping_add(di), (j as i32).wrapping_add(dj));
        falloff * falloff * falloff * falloff * gradient(hash, dx, dy)
    };
    ((corner(0, 0) + corner(i1, j1) + corner(1, 1)) * 99.0).clamp(-1.0, 1.0)
}

/// Distance to the nearest feature point, 0 to about 1.
pub fn cellular(seed: Seed, x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let mut best = f32::MAX;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (cx, cy) = (ix.wrapping_add(dx), iy.wrapping_add(dy));
            let h = seed.at(cx, cy);
            let px = cx as f32 + unit(h) - x;
            let py = cy as f32 + unit(h << 24) - y;
            best = best.min(px * px + py * py);
        }
    }
    best.sqrt().min(1.0)
}

/// Sums octaves of `noise` at doubling frequency and halving strength.
pub fn fractal(
    noise: fn(Seed, f32, f32) -> f32,
    seed: Seed,
    mut x: f32,
    mut y: f32,
    octaves: u8,
) -> f32 {
    let (mut sum, mut total, mut strength) = (0.0, 0.0, 1.0);
    for octave in 0..octaves.clamp(1, 8) {
        sum += noise(Seed(seed.0.wrapping_add(u64::from(octave) * 7919)), x, y) * strength;
        total += strength;
        strength *= 0.5;
        x *= 2.0;
        y *= 2.0;
    }
    sum / total
}

/// Offsets coordinates by noise for organic shapes.
pub fn warp(seed: Seed, x: f32, y: f32, strength: f32) -> (f32, f32) {
    (
        x + perlin(seed.derive("warp-x"), x, y) * strength,
        y + perlin(seed.derive("warp-y"), x, y) * strength,
    )
}

/// Samples `noise` along a line, for heights, temperature and moisture.
pub fn profile(noise: impl Fn(f32) -> f32, width: usize, scale: f32) -> Vec<f32> {
    (0..width).map(|x| noise(x as f32 / scale)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn noise_is_bounded_varied_and_continuous() {
        type Noise = fn(Seed, f32, f32) -> f32;
        for (name, noise) in [
            ("value", value as Noise),
            ("perlin", perlin),
            ("simplex", simplex),
            ("cellular", cellular),
        ] {
            let (mut low, mut high, mut jump) = (f32::MAX, f32::MIN, 0f32);
            for i in 0..20_000 {
                let (x, y) = (i as f32 * 0.01 - 100.0, (i / 200) as f32 * 0.37);
                let v = noise(Seed(3), x, y);
                assert!((-1.0..=1.0).contains(&v), "{name} {v}");
                low = low.min(v);
                high = high.max(v);
                jump = jump.max((v - noise(Seed(3), x + 0.01, y)).abs());
            }
            assert!(high - low > 0.8, "{name} range {low}..{high}");
            assert!(jump < 0.1, "{name} jumps by {jump}");
        }
    }
    #[test]
    fn output_is_frozen() {
        // Exact bits. A change here changes every generated world.
        let v = [
            value(Seed(1), 1.3, 2.7),
            perlin(Seed(1), 1.3, 2.7),
            simplex(Seed(1), 1.3, 2.7),
            cellular(Seed(1), 1.3, 2.7),
        ];
        assert_eq!(v.map(f32::to_bits), FROZEN);
    }
    const FROZEN: [u32; 4] = [3187945860, 1044662854, 1059285597, 1059324372];
}
