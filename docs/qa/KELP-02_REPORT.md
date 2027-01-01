# Laporan KELP-02 (Gameplay)

Branch `agents/kelp-02`. Dimulai dari `83db6f7`. Aturan: `/Volumes/Ext/DevCache/kelp-next/agents/ATURAN.md`.
Review: `REVIEW-02.md` 1 Jan 2027 03:42 — R06.01 belum selesai, laporan belum ada.
Ronde 2: laporan dan kode dibaca dengan rentang baris; implementasi R06.01 sedang dikerjakan.

Ronde 3: R06.01 diimplementasi, tes dan skenario lulus, dokumen diperbarui. Regresi `R06.01` berjalan; commit menyusul setelah hijau.

Ronde 4 (sesi ini): ditemukan 5 error clippy di `missions.rs` (`needless_borrow` pada
`ComfortError::conflict(&format!(...))` dan `drawn(&...)` di tes) yang membuat clippy gagal.
Sudah diperbaiki, `cargo clippy -D warnings` lokal hijau. Regresi `R06.01` dijalankan ulang
(log `/Volumes/Ext/DevCache/kelp-next/agents/logs/Kelp-02/R06.01`: semua 13 log `exit 0`,
483 tes, `world_qa tutorial` lulus). Commit `40bfca1`.

## Ringkasan

- Yang selesai: R06.01 (`40bfca1`), R06.03 (`1bb426a`, `f9f09b3`)
- Langkah berikutnya: R06.02 (pergantian hari di server dan profesi)
- Menunggu pemilik: tidak ada

## R06.01 · Tutorial bercabang

Status: **SELESAI** (commit `40bfca1`)

### Yang dibuat

- Dua quest cabang tetap `tutorial-grow` ("A Gardener's Start", tanam 1 benih) dan
  `tutorial-build` ("A Builder's Start", pecahkan 3 blok) di `src/listener/missions.rs`.
- `Act::Start` menolak cabang kedua bila cabang pertama sudah diambil (`other_tutorial`),
  termasuk setelah restart, karena langkah tersimpan di `QuestLog` (`quest_logs` +
  `quests_due` di `hub.save_records`). Halaman `/missions` menulis "This one stays closed".
- Paket awal tidak dibayar dua kali: kunci idempoten `supply:allowance:{account}` di ledger
  sudah mencegahnya (sudah dibuktikan skenario `garden` sebelum ronde ini); `open_bag` tidak diubah.
- Tes: `a_tutorial_branch_is_taken_once_and_the_step_survives_a_restart` (cabang ditolak dua kali,
  langkah tersimpan, reward sekali, restart, tidak ada paket kedua; 10 tes modul `missions` lulus).
- Skenario: `world_qa tutorial` (SIGKILL, pemain terlambat Charlie, Bravo tanpa hak tidak bisa
  menggantikan) lulus.
- Dokumen: `docs/rewrite/MISSIONS.md`, `CHANGELOG.md`, `MANUAL_CLIENT_CHECKLIST.md` (F43a),
  dua baris matriks R06.01 menjadi SELESAI.

### Commit dan regresi

Commit `40bfca1` "Split the tutorial into two branches taken once".
Regresi `R06.01` (`/Volumes/Ext/DevCache/kelp-next/agents/logs/Kelp-02/R06.01`): build, clippy, fmt,
docs, tests, world, listener, crash, disk, items, tiga upgrade: semua `exit 0`; 483 tes.
`git log --oneline 83db6f7..HEAD`: `40bfca1 Split the tutorial into two branches taken once`.

### Yang sudah diketahui dari pembacaan

- `src/listener/missions.rs`: `Deed` (Broke/Planted/Harvested/Bought/Sold/Caught), `ALL` berisi
  `first-furrow` (achievement), `garden-keeper` dan `day-in-the-field` (daily). Semuanya linear:
  `first-furrow` jalan sendiri, dua lainnya butuh `.after("first-furrow")`. Tidak ada cabang.
- `src/gameplay/quest.rs`: `QuestLog::observe` hanya jalan saat `Active`; `entry(q, now)` membuang
  entri bila `period` atau panjang `counts` berubah. `Goal` belum punya cabang.
- Prompt R06.01: "Simpan langkah setelah commit. Pemain yang kembali tidak menerima paket awal lagi."
- Paket awal: `open_bag` (`src/listener/ledger.rs` ~867), kunci tetap `supply:allowance:{account}`.
  `src/listener/player.rs::equip` memberi item 18 dan 32 saat spawn bila `count_of == 0`.
- `src/gameplay/dialogue.rs` sudah punya `DialogueChoice.requires_quest` dan `choose()` yang
  memeriksa ulang; itu untuk R06.04, bukan R06.01.
- `open_bag` (`src/listener/ledger.rs` ~867) memberi paket hanya bila kunci
  `supply:allowance:{account}` belum terpakai; kalau batch hilang, kunci tidak pernah tersimpan
  dan percobaan berikutnya membuat paket yang sama. `world_qa.py garden` sudah membuktikan
  restart tidak membayar dua kali.

### Rencana R06.01

- Tutorial bercabang sebagai dua quest ber-ID tetap (`tutorial-grow`, `tutorial-build`),
  `automatic` seperti achievement; cabang dipilih lewat `/mission start`, dan `QuestLog::start`
  menolak cabang kedua selama satu cabang masih berjalan (cabang buntu tidak bisa diambil dua).
- Langkah tersimpan di `QuestLog` yang ada, dengan `quests_due` di `hub.save_records`, mengikuti
  pola guild/event; tanpa dokumen baru, `deny_unknown_fields` tetap aman.
- Tes: cabang tidak ganda, langkah tersimpan setelah commit/restart, tidak ada paket kedua.

### Yang belum dibuktikan

- Tampilan di client asli (F43a, pemilik yang memeriksa).


## R06.03 · Pencapaian dan koleksi

**Aturannya diganti pemeriksa saat digabung** (`src/listener/achievements.rs`): hitungan seumur akun
dengan 19 langkah, dan koleksi dari isi tas. Yang di bawah ini menjelaskan versi sebelumnya.

Status: **SELESAI** (commit `1bb426a` aturan, hadiah dan halaman; `f9f09b3` aturan temuan)

### Yang dibuat

- Aturan murni di `src/gameplay/achievements.rs` (commit `66a1e0b` sudah ada di HEAD, tidak
  ditulis ulang): `Collection::found` (satu temuan per barang), `backfill`, `earn`, `reward_key`,
  `Achievement::met`, `achievements()` (First Seed, First Stone, First Tree, Young Collector 5
  gems). Tambahan di commit ini: `earned_now`, `Collection::paid`/`mark_paid`, `Achievement::gems`.
- `src/listener/missions.rs`: `Deed::discovery` (pecah, panen, ikan, beli; menjual, menanam, dan
  memindahkan barang tidak dihitung), `found`, `collect_achievements` (hadiah lewat
  `reward_later` dengan kunci tetap `achievement:{akun}:{id}`, `Reward::Known` tidak membayar
  lagi), `fill_collection` (backfill dari `ledger.bag` saat akun masuk, tanpa hadiah, alat 18 dan
  32 dilewati), halaman `collection_page` dengan tombol kembali ke `/profile`.
- `src/listener/tools.rs`, `src/listener.rs`: antrean `earning`, `Change::Achievements(names)`,
  `collect_achievements` dipanggil di `confirm_edits`; backfill di `Payload::Join`.
- `src/listener/hub.rs`, `cards.rs`, `menus.rs`, `records.rs`, `ledger.rs`, `storage/mod.rs`:
  perintah `/achievements` (alias `/collection`), `Place::Achievements`, dokumen
  `kelp-collections`, `collections_due` di `save_records`.
- Tes: `an_achievement_is_earned_and_paid_once_across_a_restart`,
  `a_backfill_of_a_stored_bag_is_written_once_and_pays_nothing`,
  `a_backfill_of_a_stored_record_earns_each_achievement_once`,
  `a_record_without_the_new_fields_still_reads`, plus empat tes modul `achievements` yang sudah
  ada. 12 tes `missions` lulus.
- Skenario: `world_qa achievements` (dua pemain, pemain terlambat Charlie, SIGKILL, halaman
  kosong untuk Bravo dan Charlie) lulus.
- Dokumen: `docs/rewrite/MISSIONS.md`, `CHANGELOG.md`, `MANUAL_CLIENT_CHECKLIST.md` (F43b),
  dua baris matriks R06.03 menjadi SELESAI.

### Commit dan regresi

Commit `1bb426a` "Pay achievements once and show the collection page", `f9f09b3` "Count a thing
once when it is come by, not when it is put down", `efd18f4` "Let the listener client skip an
achievement message after a dug block" (client `tools/enet_client.c`: setelah blok dipecah,
server mengirim pemberitahuan achievement sebelum pesan sambutan, dan client menganggapnya
sebagai pesan sambutan; sekarang pemberitahuan itu dilewati seperti "Collected 1 Dirt.").

Ronde ini juga memperbaiki skenario `achievements` di `tools/world_qa.py`: hadiah Young
Collector (5 gems) bisa tersimpan bersamaan dengan klaim First Furrow, jadi saldo menjadi
`gems + 15` sebelum `gems + 10` terbaca; syaratnya kini `>= gems + 10` ditambah baris
"First Furrow:`` you got 10 gems". `src/listener/tools.rs` tidak diubah: pemanggilan
`fill_collection` di `Payload::Join` ternyata sudah ada di HEAD (sisa dari stash).

Regresi `R06.03` (`/Volumes/Ext/DevCache/kelp-next/agents/logs/Kelp-02/R06.03`): build,
clippy, fmt, docs, tests, world, listener, crash, disk, items, tiga upgrade: semua `exit 0`;
491 tes; log ringkas `logs/Kelp-02/regress-R06.03.out`.

### Yang belum dibuktikan

- Tampilan di client asli (F43b, pemilik yang memeriksa).

## Status nomor

| ID | Status | Commit |
|---|---|---|
| R06.01 | SELESAI | `40bfca1` |
| R06.02 | BELUM DIMULAI | |
| R06.03 | SELESAI | `1bb426a`, `f9f09b3` |
| R06.04 | BELUM DIMULAI | |
| R09.01 | BELUM DIMULAI | |
| R09.02 | BELUM DIMULAI | |
| R09.03 | BELUM DIMULAI | |
| R09.04 | BELUM DIMULAI | |
