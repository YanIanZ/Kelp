# Laporan KELP-03 (Fitur lanjutan)

Diperbarui: 1 Jan 2027.

## Ringkasan

| ID | Status | Commit | Catatan |
|---|---|---|---|
| R05.04 | SELESAI | 44372bb, 6e53b1c | Permata lewat surat, satu entri ledger dengan barang, batas 20 parcel dan batas saldo. Bank tidak dikerjakan. |
| R01.03 | BELUM | - | Pengumuman berbayar belum ada. |
| R10.03 | BELUM | - | Hanya 3 gelar; perlu T01–T10. |
| R12.02 | BELUM | - | Mesin cuaca guild belum ada. |
| R13.01–04 | BELUM | - | E01–E24, suara, batas partikel, pilihan tanpa efek. |

## R05.04 gems lewat surat

Status: **SELESAI** (commit `44372bb`, perbaikan menyusul di commit berikutnya).

- File utama: `src/listener/ledger/parcels.rs`, `src/listener/mail.rs`,
  `src/social/mail.rs`, `src/listener/hub.rs`, `src/listener/menus.rs`,
  `src/listener/tools.rs`, `src/listener/ledger.rs`.
- Perintah pemain: `/mail gems NAME AMOUNT [text]` dan `/mail send NAME ITEM COUNT GEMS text`.
  Halaman `/mail pack NAME` punya tombol "Send only gems" dan isian "Gems to send too".
- Tes Rust (`tools/run_tests.sh`, 485 tes):
  `gems_travel_with_a_parcel_and_are_taken_once`,
  `gems_without_goods_are_paid_once_and_survive_a_crash`,
  `a_parcel_that_waits_is_taken_once_after_a_restart`,
  `parcels_survive_a_crash_and_are_taken_once_by_their_owner`,
  `parcels_are_bounded_and_wait_for_room`.
- Skenario: `world_qa lettergems` dan `world_qa letters` (dua pemain, server dibunuh SIGKILL
  di antara dua tulisan, saldo diperiksa sekali).
- Regresi: `/Volumes/Ext/DevCache/kelp-next/agents/logs/Kelp-03/R05.04-fix/`, semua `exit 0`.
- Belum dibuktikan: client asli belum melihat halaman gems (baris F45 di
  `docs/qa/MANUAL_CLIENT_CHECKLIST.md`, status PENDING_MANUAL_QA).
- Keputusan sendiri: kunci idempotensi memakai nomor receipt dan saldo saat halaman dibuka,
  bukan ID dari nama. Gems yang menunggu di parcel dibaca dari receipt, bukan dari surat,
  supaya tetap benar setelah restart dan setelah riwayat diarsipkan.

## Log langkah

- 1 Jan: `git log 83db6f7..HEAD` kosong dan working tree berisi pekerjaan R05.04 yang belum
  di-commit. Dilanjutkan, diperbaiki (`gems_held` membaca receipt, `Change::Purse` dan
  `Change::PurseOf`), skenario ditambah, regresi hijau, commit `44372bb`.

## Menunggu pemilik

- Bank di R05.04 (tidak dikerjakan sesuai `KELP-03.md`).
