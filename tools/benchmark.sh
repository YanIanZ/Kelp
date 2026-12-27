#!/bin/sh
set -eu
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
sed -n '193,265p' "$1" > "$tmp/run.rs"
cat >> "$tmp/run.rs" <<'RS'
fn main(){
 use std::hint::black_box;
 let input=[0u8;56];
 for _ in 0..5 {
 let start=std::time::Instant::now();
 for _ in 0..1000000 {black_box(PlayerMoving::unpack(black_box(&input)).unwrap());}
 println!("{} ns/packet",start.elapsed().as_nanos() as f64/1e6);
 }
}
RS
rustc --edition=2021 -O "$tmp/run.rs" -o "$tmp/run"
"$tmp/run"
