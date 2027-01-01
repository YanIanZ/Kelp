# Laporan Carbon (R03, R04.03, R06, R13, R01.03, R05.04)

## Ringkasan
- **Selesai, lolos tes:** R04.03, R03.03.
- **Langkah berikutnya:** R03.01, R13, R06, R01.03 dan R05.04.
- **Menunggu pemilik:** cek client F70 dan F71. Bank di R05.04 tidak dikerjakan.
- Agent Carbon berhenti karena batas pemakaian setelah menulis R04.03. Pemeriksa (Claude) melanjutkan dari sana.

## R04.03 Persilangan dan jurnal
- Status: SELESAI di tes, belum terlihat di client asli
- Kode: `src/listener/diary.rs`, `src/listener/farm.rs`, `src/listener/ledger.rs`
- Tes Rust: `splices_are_noted_once_in_any_order_and_bounded`, `invalid_denied_or_repeated_splices_keep_stock_and_log_once`, `a_crash_between_the_world_and_the_diary_still_keeps_the_discovery`
- Skenario: `diary`, dengan orang asing, pengunjung terlambat dan SIGKILL
- Regresi: `kelp-next/gemini/logs-carbon/r0403`, 13 dari 13 lolos, 436 tes Rust
- Batasan: suara S091 belum diputuskan. Orang asing dengan pasangan benih yang tidak cocok membaca "do not mix" sebelum haknya diperiksa; tidak ada yang berubah.
- Keputusan sendiri: asal persilangan disimpan di petak dalam transaksi yang sama dengan benihnya, dan jurnal dibangun kembali dari sana setelah server mati.
- Tes lama yang dibetulkan: skenario `barns` memecahkan ayam yang mungkin sudah siap panen lagi. Sekarang ia memanen dulu.

## R03.03 Sinyal mesin (uap)
- Status: SELESAI di tes, belum terlihat di client asli
- Kode: `src/listener/steam.rs`, `src/listener/ledger/steam.rs`, dokumen `docs/rewrite/STEAM.md`
- Tes Rust: lima di `steam::tests`, dan `a_burst_is_one_edit_stays_in_its_area_and_leaves_nothing_behind`
- Skenario: `steams`, dengan orang asing, pengunjung terlambat, pipa yang pecah dan SIGKILL
- Regresi: `kelp-next/gemini/logs-carbon/r0303`, 442 tes Rust. 12 dari 13 lolos sekaligus; `world` gagal hanya di `ways`, yang menghitung hasil `/find door` (sekarang 5 karena Steam Door). Setelah angkanya dibetulkan `ways` diulang sendiri dan lolos
- Batasan: Steam Engine dan Steam Organ tidak dijual, karena byte tambahan yang diharapkan client hanya tebakan. Gambar uap yang bergerak (paket 32) tidak dikirim dengan alasan yang sama. Apakah client menganggap duri padat belum diketahui (F71).
- Keputusan sendiri: satu semburan adalah satu transaksi tanpa antrean; uap berhenti di batas lahan gembok; siapa pun boleh melompat ke stomper.
