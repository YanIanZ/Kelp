# Laporan KELP-03 (Fitur lanjutan)

Diperbarui: 1 Jan 2027.

## Ringkasan

| ID | Status | Commit | Catatan |
|---|---|---|---|
| R05.04 | SELESAI | 44372bb, 6e53b1c | Permata lewat surat, satu entri ledger dengan barang, batas 20 parcel dan batas saldo. Bank tidak dikerjakan. |
| R01.03 | SELESAI | d04ba04, 619cb30, bb5a9af, bfd7a17, defff02 | Pengumuman berbayar dengan pratinjau, harga, batas waktu, mute, blokir dan pemulihan setelah crash. |
| R10.03 | SEBAGIAN | 6d8553f + commit berikutnya | 7 gelar, 4 dari pencapaian. T06 dan T10 menunggu R09.02. |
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

## R01.03 pengumuman berbayar

**Ditulis ulang oleh pemeriksa saat digabung.** Pembatalan mengembalikan harga sesudah semua orang
membaca barisnya, jadi siaran bisa gratis tanpa batas, dan tiap start mengembalikan harga semua
siaran yang sudah lewat. Yang berlaku sekarang ada di `docs/rewrite/ANNOUNCE.md`.

Status: **SELESAI** (commit `d04ba04`, `619cb30`, `bb5a9af`, `bfd7a17`, `defff02`).

- File utama: `src/listener/announce.rs`, `src/listener/ledger/announcements.rs`,
  `src/listener/hub.rs`, `src/listener/tools.rs`, `src/listener/ledger.rs`,
  `docs/rewrite/ANNOUNCE.md`.
- Perintah pemain: `/announce preview TEXT` (harga dan jumlah penerima, tanpa biaya),
  `/announce text TEXT` (bayar dan siarkan), `/announce list`, `/announce cancel` (ambil kembali
  dalam 60 detik, harga kembali satu kali). Mute menolak siaran dan pembatalan.
- Tes Rust (`tools/run_tests.sh`): `a_paid_line_reaches_whoever_does_not_ignore_the_sender`,
  `a_price_is_taken_before_the_line_and_given_back_once`,
  `a_price_stored_without_the_line_is_taken_back_once`,
  `a_price_without_a_line_comes_back_after_a_restart`,
  `a_muted_player_cannot_announce`, `a_line_goes_out_of_date_and_stays_bounded`,
  `a_line_is_checked_like_a_chat_line`, `only_the_owner_takes_it_back_while_it_is_live`.
- Skenario: `world_qa announce` (tiga pemain, server dibunuh SIGKILL di antara harga dan siaran).
- Regresi: `/Volumes/Ext/DevCache/kelp-next/agents/logs/Kelp-03/R01.03/`, semua `exit 0`,
  494 tes.
- Belum dibuktikan: client asli belum melihat perintah `/announce` (baris F52 di
  `docs/qa/MANUAL_CLIENT_CHECKLIST.md`).
- Keputusan sendiri: baris disimpan di dokumen `Announce` lewat `Document<Record>`; saat server
  mati di antara harga dan baris, baris yang belum tercatat dibuang dan harganya dikembalikan
  satu kali oleh `recover_announcements`. Pratinjau menyebut jumlah penerima yang tidak
  mengabaikan pengirim.

## R10.03 gelar dan lencana

Status: **SEBAGIAN** (commit `6d8553f`, `76a9c12`, `a2b604b`).

- File utama: `src/players/persona.rs`, `src/listener/persona.rs`, `src/listener/achievements.rs`,
  `tools/world_qa.py`, `docs/rewrite/PERSONA.md`.
- Perintah pemain: `/title`, `/title green|planner|salt|curator` (juga badge, black, gardener).
  `/title` menunjukkan yang belum didapat berwarna abu-abu dengan syarat dari tabel pencapaian.
- Tes Rust: `titles_from_achievements_take_their_feat_and_only_one_suffix_is_worn`,
  `a_title_of_an_achievement_is_worn_only_while_it_is_earned`.
- Skenario: `world_qa titles` (tiga pemain, pengamat terlambat, server dibunuh SIGKILL):
  Bravo tidak bisa memakai gelar, halaman `/title` menyebut syaratnya, Alpha memanen pohon
  sampai Green Fingers, memasangnya, Bravo melihat nama sekali, Charlie yang datang terlambat
  melihat nama yang sama tanpa suara lama, dan sesudah server dibunuh gelar masih terpakai.
- Catatan regresi: percobaan pertama `R10.03` gagal di `world_qa goods` (klien Alpha belum
  menerima pakaian kedua); `goods` lolos saat dijalankan sendiri, percobaan ulang regresi juga
  `world.log` lolos. Percobaan kedua gagal di `fmt` karena `grant` di `achievements.rs`
  belum terformat (sejak `6d8553f`), diperbaiki di `a2b604b`; percobaan ketiga 518 tes hijau.
- T01–T05, T07–T09: dicakup (katalog 7 gelar, hak milik, sumber, satu akhiran, konflik,
  replikasi). T06 masa berlaku dan T10 Juara Arus: **menunggu R09.02** (musim).
- Regresi: `/Volumes/Ext/DevCache/kelp-next/agents/logs/Kelp-03/R10.03/`, semua `exit 0`,
  518 tes.
- Belum dibuktikan: client asli belum melihat halaman `/title` (baris F68 di
  `docs/qa/MANUAL_CLIENT_CHECKLIST.md`).
- Keputusan sendiri: hak gelar pencapaian dibaca ulang dari `Feats::has` tiap kali nama digambar,
  tidak disimpan di Persona; pilihan yang tersimpan tetap ada dan dipakai lagi bila hak kembali.
  Skenario memakai Green Fingers (10 panen) karena Town Planner (1000 blok) terlalu lama untuk
  regresi; jalur kodenya sama.

## Log langkah

- 1 Jan: `git log 83db6f7..HEAD` kosong dan working tree berisi pekerjaan R05.04 yang belum
  di-commit. Dilanjutkan, diperbaiki (`gems_held` membaca receipt, `Change::Purse` dan
  `Change::PurseOf`), skenario ditambah, regresi hijau, commit `44372bb`.
- 1 Jan: R01.03 diperbaiki: pratinjau menyebut jumlah penerima, harga yatim dikembalikan sekali
  lewat `recover_announcements`, skenario `announce` menerima dua hasil crash yang konsisten,
  dokumen diperbarui (`bfd7a17`), regresi hijau 494 tes (`defff02`).

## Menunggu pemilik

- Bank di R05.04 (tidak dikerjakan sesuai `KELP-03.md`).
