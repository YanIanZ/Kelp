# Laporan Pengerjaan R01–R15 (Kelp-gemini)

## Ringkasan
- **Selesai (domain + runtime diverifikasi reviewer)**: `R07.01` (`87d6798`, perbaikan `REVIEW-1.md` di `928ffef`)
- **Selesai (domain + tes Rust, runtime terhalang sandbox soket lokal)**: `R07.02` (`928ffef`)
- **Langkah berikutnya**: `R07.03` (Kontribusi anggota guild), lalu `R07.04`, `R08.01–R08.04`, `R12.02`, `R06.01–R06.04`, `R04.03`, `R10.03`, `R09.01–R09.03`, `R03.01/R03.03`, `R13.01–R13.04`, `R01.03/R05.04`, `R11.04/R15.03/R15.04`, `D001–D128/E01–E24/X01–X07`.
- **Menunggu pemilik**:
  - Verifikasi di client asli (`F35–F49` di `docs/qa/MANUAL_CLIENT_CHECKLIST.md`).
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

## R07.02 Hak dan gudang guild
- Status: SEBAGIAN
- Commit: `928ffef`
- Kode: `src/economy/exchange.rs`, `src/social/groups.rs`, `src/social/mod.rs`, `src/listener/ledger/vault.rs`, `src/listener/ledger.rs`, `src/listener/records.rs`, `src/listener/hub.rs`, `src/listener/menus.rs`, `src/listener/guilds.rs`, `docs/rewrite/GUILDS.md`, `docs/qa/audio-map.csv`, `docs/qa/MANUAL_CLIENT_CHECKLIST.md`
- Tes Rust: `social::groups::tests::vault_rights_revocation_policy_and_bounded_log`, `listener::ledger::vault::tests::{vault_deposit_withdraw_idempotent_and_crash_safe, vault_rejects_tools_missing_items_and_bag_overflow}`, `listener::guilds::tests::{guild_vault_rights_revocation_receipts_and_restart, crash_after_first_vault_deposit_keeps_items_and_receipts}`
- Skenario: `guilds` di `tools/world_qa.py` (diperluas dengan setor, penolakan kebijakan Officer, promosi/ambil, demosi/penolakan, ubah kebijakan, dialog gudang & log, penolakan non-anggota, restart SIGKILL, larangan bubar saat gudang masih berisi, serta uji halaman dialog lama setelah pindah guild; lulus `py_compile`)
- Regresi: `cargo fmt --check`, `cargo clippy --offline --locked --all-features --all-targets -j 3 -- -D warnings`, `python3 tools/check_docs.py` (92 dokumen konsisten), `python3 -m py_compile tools/world_qa.py`, dan `cargo test --offline --locked --lib --tests -j 3 -- --skip control_socket --skip flood_of_passwords --skip silent_control` (302 unit test + 21 suite integrasi / 107 tes lolos, exit 0).
- Belum dibuktikan / batasan: Skenario `world_qa.py guilds` dan `regress.sh` penuh (bagian soket lokal & `hdiutil`) belum dijalankan di sandbox karena Seatbelt memblokir bind soket lokal. Belum dilihat di client asli (butuh cek `F49`). Suara `S092–S095` tetap `blocked` di `docs/qa/audio-map.csv` hingga dicek di client asli.
- Keputusan yang kuambil sendiri: Menjadikan ledger sebagai satu-satunya sumber kebenaran isi gudang (20 slot per guild) dan catatan transaksi gudang (dibaca langsung dari kuitansi permanen ledger, tanpa jendela crash dua-tulis antara ledger dan `Document<Groups>`). Kebijakan penarikan default adalah `Officer` (hanya Leader dan Officer yang boleh menarik, semua anggota boleh menyetor) dan dapat diubah oleh Leader lewat `/guild vault policy member|officer|leader`. Pembubaran guild ditolak selama gudang masih menyimpan barang.
