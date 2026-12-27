use std::{hint::black_box, time::Instant};

fn legacy(frame: &[u8]) -> (f32, f32) {
    let p = PlayerMoving::unpack(&frame[4..]).unwrap();
    (p.x / 32., p.y / 32.)
}

fn kelp(frame: &[u8]) -> (f32, f32) {
    coordinates(frame).unwrap()
}

fn measure(frames: &[[u8; 60]], decode: impl Fn(&[u8]) -> (f32, f32)) -> f64 {
    let start = Instant::now();
    for i in 0..1_000_000 {
        black_box(decode(black_box(&frames[i % frames.len()])));
    }
    start.elapsed().as_nanos() as f64 / 1e6
}

fn main() {
    let mut frames = [[0u8; 60]; 256];
    for (i, f) in frames.iter_mut().enumerate() {
        f[0] = 4;
        f[28..32].copy_from_slice(&(128. + i as f32 / 8.).to_le_bytes());
        f[32..36].copy_from_slice(&(160. - i as f32 / 8.).to_le_bytes());
        assert_eq!(legacy(f), kelp(f));
    }
    measure(&frames, legacy);
    measure(&frames, kelp);
    println!("round legacy_ns kelp_ns");
    for i in 1..=6 {
        let (a, b) = if i % 2 == 1 {
            (measure(&frames, legacy), measure(&frames, kelp))
        } else {
            let b = measure(&frames, kelp);
            (measure(&frames, legacy), b)
        };
        println!("{i} {a:.3} {b:.3}");
    }
}
