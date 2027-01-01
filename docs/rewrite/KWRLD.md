# `.kwrld`

One world in one file, for backups of single worlds and for moving them. Files are copies.
What counts is in the database, and no file ever replaces it.

- Container: Comfort's Compact Format, application `KWRL`, schema 1.
- Sections and layers are described in `src/formats/world.rs`.
- Limits: 32 MiB unpacked, a million tiles, at most 256 times smaller by compression.
- A fingerprint of the terrain and the number of stored chunks are checked at every import.

| Command | Does |
|---|---|
| `dev world-export --in DATABASE --world NAME --out FILE.kwrld` | Copies a world with its owner, rights and log. Never replaces a file |
| `dev world-import --root DIR --in FILE.kwrld --as NAME` | Adds it under a new name |
| `dev world-inspect --in FILE.kwrld` | Shows it. All world tools read these files |

An import leaves out owner, rights, containers and planted seeds. A file can be imported any
number of times, so everything of value in it would be duplicated. The server must be
stopped. The lock on the database ensures that.

## Size of chunks

Mean of the 16 presets of terrain, `dev world-format --rounds 10`, Apple M2, release build,
2026-12-30. The machine was in use, so the times are rough. The sizes are exact.

| World | Format | KiB | Encode | Load | One chunk |
|---|---|--:|--:|--:|--:|
| 100 x 60 | Snapshot in the database | 7.2 | 0.05 ms | 0.03 ms | |
| 100 x 60 | 8 x 8 | 7.5 | 0.6 ms | 0.3 ms | 13 us |
| 100 x 60 | 16 x 16 | 4.4 | 0.5 ms | 0.3 ms | 11 us |
| 100 x 60 | **32 x 32** | 3.5 | 0.7 ms | 0.3 ms | 25 us |
| 100 x 60 | 64 x 64 | 3.0 | 0.5 ms | 0.3 ms | 53 us |
| 500 x 300 | Snapshot in the database | 131.0 | 1.3 ms | 0.7 ms | |
| 500 x 300 | 8 x 8 | 132.5 | 16 ms | 32 ms | 325 us |
| 500 x 300 | 16 x 16 | 66.6 | 11 ms | 10 ms | 57 us |
| 500 x 300 | **32 x 32** | 48.1 | 12 ms | 7 ms | 39 us |
| 500 x 300 | 64 x 64 | 40.2 | 8 ms | 6 ms | 88 us |

Files use 32 x 32: half the size of a snapshot or less, and a single chunk stays cheap. The
database keeps its snapshots and deltas, because it writes them every five seconds and they
take a tenth of the time.
