# Sounds

State on 2026-12-31. `audio-map.csv` has a decision for each of the 190 triggers of the
assignment, `audio-coverage.json` the counts.

**Nobody has listened yet.** The scripted client only shows that a packet arrived, how often, and
that others did not get it. What is heard, when, and how loud needs a stock client. No offset
between picture and sound was measured.

| Decision | Meaning |
|---|---|
| `play` | The server sends it |
| `client-native` | A guess: the client plays it by itself, so the server must not. To be heard before it counts |
| `intentional-silence` | Nothing is sent. A text or picture is enough |
| `blocked` | No trigger in Kelp yet, or no decision |

## What is sent

| Trigger | When | Who hears it | Checked by |
|---|---|---|---|
| S088, S138 | The reward of a mission is stored. One sound, also with a title | The player | `world_qa.py garden`: once each, nothing for others, nothing after a restart |
| S139, S140 | A changed title is stored | The player | Not yet |
| S066 | Somebody wants to trade | Whoever is asked | Not yet |
| S126 | A fish bites | The world | The splash is checked, the sound is not |

- Kelp sends names of files that the client has. No sound is part of this repository, so there
  is nothing to license.
- A sound is sent once and never kept. Whoever enters later or connects again hears nothing old.
- The server starts no loops, so none can be left over. Weather, water and music are loops of
  the client, which end with the world.
- Volume and mute are settings of the client. Everything with a sound also has a text.
