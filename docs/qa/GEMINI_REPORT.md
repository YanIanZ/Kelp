# Laporan Pengerjaan R01–R15 (Kelp-gemini)

> Laporan ini berhenti pada R07.03. R07.03 dan R07.04 setelah itu diselesaikan ulang oleh
> reviewer: poin, milestone dan penyimpanannya berubah. Yang berlaku ada di
> [GUILDS.md](../rewrite/GUILDS.md) dan di matriks fitur.

## Ringkasan
- **Selesai (domain + runtime diverifikasi reviewer)**: `R07.01` (`87d6798`, perbaikan `REVIEW-1.md` di `928ffef`)
- **Selesai (domain + tes Rust, runtime terhalang sandbox soket lokal)**: `R07.02` (`928ffef`, perbaikan `REVIEW-2.md`), `R07.03` (Kontribusi anggota guild)
- **Langkah berikutnya**: `R07.04` (Papan peringkat guild & klaim hadiah siklus), lalu `R08.01–R08.04`, `R12.02`, `R06.01–R06.04`, `R04.03`, `R10.03`, `R09.01–R09.03`, `R03.01/R03.03`, `R13.01–R13.04`, `R01.03/R05.04`, `R11.04/R15.03/R15.04`, `D001–D128/E01–E24/X01–X07`.
- **Menunggu pemilik**:
  - Verifikasi di client asli (`F35–F50` di `docs/qa/MANUAL_CLIENT_CHECKLIST.md`).
  - Bank di `R05.04`, pembayaran uang asli, dan kasino/judi (tidak dikerjakan).
  - Menjalankan ulang skenario soket lokal (`world_qa.py`, `listener_qa.py`, `crash_qa.py`, `disk_qa.py`, dan 3 tes soket Unix) di luar batasan sandbox Seatbelt yang memblokir bind soket lokal dan `hdiutil`.

## R07.01 Keanggotaan
- Status: SELESAI (runtime `world_qa guilds` diverifikasi reviewer; semua 9 temuan `REVIEW-1.md` diperbaiki di `928ffef`)
- Commit: `87d6798`, perbaikan review `928ffef`
- Kode: `src/social/groups.rs`, `src/storage/mod.rs`, `src/listener/ledger.rs`, `src/listener/records.rs`, `src/listener/guilds.rs`, `src/listener/hub.rs`, `src/listener/menus.rs`
- Tes Rust: `social::groups::tests::{expired_invites_are_refused_and_pruned, leader_transfer_and_sequential_leaves_keep_exactly_one_leader, duplicate_names_and_guild_cap_are_refused}`, `listener::guilds::tests::{guild_lifecycle_revoked_rights_expired_invites_and_restart, stale_dialog_page_is_refused_after_changing_guilds, guild_join_and_leave_notify_all_members_not_only_leader}`
- Skenario: `guilds` di `tools/world_qa.py` (sudah terdaftar di `__main__`, lulus `py_compile`)
- Regresi: `/Volumes/Ext/DevCache/kelp-next/gemini/logs/baseline/` (baseline); diverifikasi reviewer untuk `87d6798`, dan diperiksa ulang setelah `928ffef` dengan `cargo fmt --check`, `cargo clippy --offline --locked --all-features --all-targets -j 3 -- -D warnings`, `python3 tools/check_docs.py` (92 dokumen konsisten), serta `cargo test --offline --locked --lib --tests` (302 unit test + 21 suite integrasi / 107 tes lolos, exit 0; 3 tes soket Unix dilewati karena sandbox `Operation not permitted`).
- Belum dibuktikan / batasan: Belum dilihat di client asli (butuh cek `F48`). Skenario `guilds` yang diperluas pada `928ffef` belum dijalankan ulang di sandbox karena blokir soket lokal.
- Keputusan yang kuambil sendiri: Menyimpan state guild di `Document<Groups>` (`kelp-groups`), membatasi maksimal 256 guild per server dengan nama unik case-insensitive, undangan kedaluwarsa 24 jam, suksesi otomatis ke anggota paling senior (peringkat tertinggi, lalu `AccountId` terkecil), pemeriksaan ID guild pada halaman dialog lama agar tidak ada lintas akses setelah pindah guild, serta notifikasi grup yang menghormati daftar blokir (`relations.ignores`).

## R07.02 Hak dan gudang guild (+ Perbaikan REVIEW-2 #1–#5)
- Status: SEBAGIAN
- Commit: `928ffef` (awal), perbaikan `REVIEW-2.md` pada commit R07.03
- Kode: `src/economy/exchange.rs`, `src/social/groups.rs`, `src/social/mod.rs`, `src/listener/blocks.rs`, `src/listener/ledger/vault.rs`, `src/listener/ledger.rs`, `src/listener/records.rs`, `src/listener/hub.rs`, `src/listener/menus.rs`, `src/listener/guilds.rs`, `docs/rewrite/GUILDS.md`, `docs/qa/audio-map.csv`, `docs/qa/MANUAL_CLIENT_CHECKLIST.md`
- Bukti tes gagal sebelum perbaikan REVIEW-2:
  1. `recreated_guild_with_same_name_does_not_inherit_old_vault_or_log`: gagal pada kode lama karena guild baru dengan nama sama mewarisi log `#4`/`#3` dari guild lama.
  2. `recreated_guild_with_same_name_does_not_inherit_old_contributions`: gagal pada kode lama karena guild baru dengan nama sama mewarisi `Cycle #1 - Tide / Total: 50 pts`.
  3. `vault_and_contribute_accept_two_word_item_names`: gagal pada kode lama dengan `count: expected a number from 1 to 200` saat menerima `"cave background 5"`.
  4. `vault_survives_ledger_receipt_archiving`: gagal pada kode lama dengan `The guild vault is empty.` setelah `archive_receipts(0)`.
- Tes Rust: `social::groups::tests::{vault_rights_revocation_policy_and_bounded_log, serials_never_repeat_and_legacy_v1_json_loads_cleanly}`, `listener::blocks::tests::named_accepts_spaces_underscores_and_seeds`, `listener::ledger::vault::tests::{vault_deposit_withdraw_idempotent_and_crash_safe, vault_rejects_tools_missing_items_and_bag_overflow}`, `listener::guilds::tests::{guild_vault_rights_revocation_receipts_and_restart, crash_after_first_vault_deposit_keeps_items_and_receipts, recreated_guild_with_same_name_does_not_inherit_old_vault_or_log, vault_survives_ledger_receipt_archiving, vault_and_contribute_accept_two_word_item_names, vault_and_contrib_backpack_pickers_submit_by_item_id}`
- Skenario: `guilds` di `tools/world_qa.py` (memperbaiki urutan log gudang menjadi terbaru-dulu sesuai REVIEW-2 #5; lulus `py_compile`)
- Regresi: `cargo fmt --check`, `cargo clippy --offline --locked --all-features --all-targets -j 3 -- -D warnings`, `python3 tools/check_docs.py` (93 dokumen konsisten), `python3 -m py_compile tools/world_qa.py`, dan `cargo test --offline --locked --lib --tests -j 3 -- --skip control_socket --skip flood_of_passwords --skip silent_control` (314 unit test + 21 suite integrasi / 107 tes lolos, exit 0).
- Belum dibuktikan / batasan: Skenario `world_qa.py guilds` dan `regress.sh` penuh belum dijalankan di sandbox karena Seatbelt memblokir bind soket lokal. Belum dilihat di client asli (butuh cek `F49`). Suara `S092–S095` tetap `blocked` di `docs/qa/audio-map.csv`.
- Keputusan yang kuambil sendiri: Menambahkan `serial: u64` monotonik yang tidak pernah dipakai ulang pada `Group` (dengan deserialisasi kompatibel data V1 lama) agar guild yang dibuat ulang dengan nama sama terisolasi total. Memindahkan isi dan log gudang persisten ke `Document<Groups>` yang direkonsiliasi dari kuitansi ledger saat startup (`Hub::load`) agar `archive_receipts` tidak pernah mengosongkan gudang, serta memperbaiki `open_bag` agar mengecek `Economy::is_used`. Menambahkan parser item multi-kata (kanan-ke-kiri) serta dialog pemilih ransel/gudang (`GuildVaultPick`/`Put`/`Take`).

## R07.03 Kontribusi anggota guild
- Status: SEBAGIAN
- Commit: (commit R07.03 berikutnya)
- Kode: `src/social/league.rs`, `src/social/mod.rs`, `src/storage/mod.rs`, `src/listener/ledger/league.rs`, `src/listener/ledger.rs`, `src/listener/records.rs`, `src/listener/tools.rs`, `src/listener/missions.rs`, `src/listener/menus.rs`, `src/listener/hub.rs`, `src/listener/guilds.rs`, `docs/rewrite/GUILDS.md`, `docs/qa/MANUAL_CLIENT_CHECKLIST.md`
- Tes Rust: `social::league::tests::{milestones_and_top_contributors_are_deterministic, reconcile_receipt_is_idempotent_and_respects_cycle, switching_guilds_freezes_membership_and_never_double_counts}`, `listener::ledger::league::tests::guild_contribution_consumes_item_idempotently_and_survives_restart`, `listener::guilds::tests::{guild_contributions_milestones_deeds_and_switch_freeze, crash_after_contribution_ledger_commit_recovers_points, recreated_guild_with_same_name_does_not_inherit_old_contributions, vault_and_contribute_accept_two_word_item_names, vault_and_contrib_backpack_pickers_submit_by_item_id}`
- Skenario: `guilds` di `tools/world_qa.py` (diperluas dengan kontribusi item, milestone 100 pts, daftar kontributor teratas, pembekuan kontribusi setelah pindah guild di siklus sama, isolasi guild yang dibuat ulang, penolakan pengunjung terlambat, dan persistensi pasca-SIGKILL; lulus `py_compile`)
- Regresi: `cargo fmt --check`, `cargo clippy --offline --locked --all-features --all-targets -j 3 -- -D warnings`, `python3 tools/check_docs.py` (93 dokumen konsisten), `python3 -m py_compile tools/world_qa.py`, dan `cargo test --offline --locked --lib --tests -j 3 -- --skip control_socket --skip flood_of_passwords --skip silent_control` (314 unit test + 21 suite integrasi / 107 tes lolos, exit 0).
- Belum dibuktikan / batasan: Skenario `world_qa.py guilds` belum dijalankan di sandbox karena blokir soket lokal. Belum dilihat di client asli (butuh cek `F50`). Suara `S096–S097` tetap `blocked` di `docs/qa/audio-map.csv`.
- Keputusan yang kuambil sendiri: Menyimpan state siklus aktif di `Document<ActiveCycle>` (`kelp-league`) dengan kunci `serial: u64` guild. Kontribusi item dikonsumsi secara atomik dan idempoten melalui ledger (`contribute_later`, 10 poin/item) dengan rekonsiliasi crash saat startup di `Hub::load`, ditambah kontribusi aksi bermain (1 poin/blok hancur, 2 poin/panen pohon, 20 poin/misi selesai), milestone deterministik `[100, 300, 600, 1000]`, serta pembekuan kontribusi pemain yang keluar atau dikeluarkan dari guild selama siklus berjalan.
