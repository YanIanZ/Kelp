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

- Yang selesai: R06.01 (`40bfca1`)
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


## Status nomor

| ID | Status | Commit |
|---|---|---|
| R06.01 | SELESAI | `40bfca1` |
| R06.02 | BELUM DIMULAI | |
| R06.03 | BELUM DIMULAI | |
| R06.04 | BELUM DIMULAI | |
| R09.01 | BELUM DIMULAI | |
| R09.02 | BELUM DIMULAI | |
| R09.03 | BELUM DIMULAI | |
| R09.04 | BELUM DIMULAI | |
