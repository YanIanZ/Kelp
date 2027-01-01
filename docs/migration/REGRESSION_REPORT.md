# Regressions

Newest first. macOS, Apple silicon, debug build.

| Date | Change | Result |
|---|---|---|
| 2026-12-31 | Mannequins | 332 Rust tests with documentation examples, Clippy, `listener_qa.py` alone and with both moves, all eight parts of `world_qa.py`, `crash_qa.py` passed. Start with the item file of client 5.63 passed, 718 blocks. Linux, load and Nemo were not run |
| 2026-12-31 | Display blocks, shelves, donation boxes | 330 Rust tests with documentation examples, Clippy, `listener_qa.py` alone and with both moves, all seven parts of `world_qa.py`, `crash_qa.py` passed. The rule that protects containers first refused to move an area with chests, which a test found. After the correction the Rust tests, Clippy, `crash_qa.py` and five parts of `world_qa.py` ran again, not `pages`, `ways` and `listener_qa.py`. Start with the item file of client 5.63 passed, 713 blocks. Linux, load and Nemo were not run |
| 2026-12-31 | Dice and rock, paper, scissors | 326 Rust tests with documentation examples, Clippy, `listener_qa.py` alone and with both moves, all six parts of `world_qa.py`, `crash_qa.py` passed. After the packet for a roll was added, the Rust tests, Clippy and the parts `games` and `goods` ran again. Start with the item file of client 5.63 passed, 713 blocks. Linux, load and Nemo were not run |
| 2026-12-31 | Boards and mailboxes | 322 Rust tests with documentation examples, Clippy, `listener_qa.py` alone and with both moves, all five parts of `world_qa.py`, `crash_qa.py` passed. Start with the item file of client 5.63 passed, 707 blocks. Linux, load and Nemo were not run |
| 2026-12-30 | Signs | 305 Rust tests with documentation examples, Clippy, `listener_qa.py` with and without a move, both parts of `world_qa.py`, `crash_qa.py` passed |
| 2026-12-30 | Doors and portals | 309 Rust tests with documentation examples, Clippy, `listener_qa.py` with and without a move, all parts of `world_qa.py`, `crash_qa.py` passed. Found on the way: the native renderer had no checkbox, and a destination accepted a line break |
| 2026-12-30 | Auctions and offers for all goods | 303 Rust tests with documentation examples, Clippy, `listener_qa.py` with and without a move, both parts of `world_qa.py`, `crash_qa.py` passed |
| 2026-12-30 | Gems from trees | 303 Rust tests with documentation examples, Clippy, `listener_qa.py` with and without a move, both parts of `world_qa.py`, `crash_qa.py` passed. `listener_qa.py` without a move had failed since aaf519f, because its client expected a dug block in the bag at once. Only the variant with a move was run for that commit |
| 2026-12-31 | Broken blocks are lost | 319 Rust tests with documentation examples, Clippy, `listener_qa.py` alone and with both moves, all four parts of `world_qa.py`, `crash_qa.py` passed. Prices with the item file of client 5.63 looked at. Linux, load and Nemo were not run |
| 2026-12-30 | Blocks that act | 319 Rust tests with documentation examples, Clippy, `listener_qa.py` alone and with both moves, all parts of `world_qa.py`, `crash_qa.py` passed. Start with the item file of client 5.63 passed, 703 blocks. Linux, load and Nemo were not run |
| 2026-12-30 | W25, status, titles, notebook | 318 Rust tests with documentation examples, Clippy, `listener_qa.py` alone and with both moves, all parts of `world_qa.py`, `crash_qa.py` passed. A title was never seen by a client program, because none reaches level 125. Linux, load and Nemo were not run |
| 2026-12-30 | Accounts in redb | 307 Rust tests with documentation examples, Clippy, `listener_qa.py` alone and with moves from 11b3ed0 and 1bfdfa4, all parts of `world_qa.py`, `crash_qa.py` passed. Linux, load and Nemo were not run |
| 2026-12-30 | W09, Comfort 1.7 and redb | 300 Rust tests with documentation examples, Clippy, `listener_qa.py` with a move from 11b3ed0, both parts of `world_qa.py`, `crash_qa.py` passed. Linux, load and Nemo were not run |
| 2026-12-30 | W07 and W08 | 281 Rust tests, Clippy, `listener_qa.py`, both parts of `world_qa.py`, `crash_qa.py`, `retro_qa.py` passed. Start with the item file of client 5.63 passed. PostgreSQL, Linux and load were not run |

## Found on the way

| Defect | Effect | Now |
|---|---|---|
| The network helper stops at a kind of packet that it does not know | The first new kind of packet ended the server for everyone | Such packets are dropped and counted before the helper. A test compares both lists |
