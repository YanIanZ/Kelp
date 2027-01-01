# Kelp UI

The owner decided on 2026-12-30: the shop follows the store of Wureta, the profile is the
character sheet and the trade is the balance, both concept B on
[the first board](../../design/prototypes/first-nine.html). All three run in Kelp and were
not seen in a stock client yet. The
[second board](../../design/prototypes/second-round.html) stays as a record.

The profile shows only what Kelp knows: role and world, worlds owned, and for oneself bag,
balance and friends. Level, clothes, blocks placed and the date of joining are in the
concept, but Kelp does not record them. The avatar and two columns cannot be drawn.

Claude Design could not be used: no tool for it is available in this environment, only an
import into Vercel. The board is a local page instead.

## Idea

A pixel sandbox by the water. Two marks make a dialog recognizable: stepped corners, and a
waterline of steps between the title and the content. Everything else stays quiet: flat
surfaces, one column, short sentences, icons drawn as pixels.

- One emerald button in a dialog, for the step most players want.
- Gold is for prices and balances only. Red is for what cannot be taken back or is lost.
- No decoration that a client cannot draw may carry information.

## Tokens

| Token | Value | Closest text code in the client |
|---|---|---|
| Background, surface, raised, hover | `#0B1728` `#123A2A` `#1C3B54` `#254D68` | `set_bg_color`, button colors |
| Border | `#4FA86C` | `set_border_color` |
| Primary, dark edge | `#35D6A0` `#209B78` | Green `2` |
| Price, balance | `#FFD166` | Yellow `9` |
| Warning, changed | `#FFBE55` | Yellow `9` |
| Danger | `#FF6577` | Red `4` |
| Information, focus | `#55D9FF` | Aqua `3` |
| Text, secondary, disabled | `#F1F7FF` `#B3C8DD` `#829BB3` | White `w`, soft `o`, gray `s` |

Rarity, guilds, premium and staff get tokens when a screen needs them.

## Components

The board builds every dialog from one description, which gives the picture and the markup
for the client. The same split belongs into `src/dialogs`: the components exist there, the
native renderer does not use most of these controls yet.

| Component | Control of the client | In `src/dialogs` today |
|---|---|---|
| Title with icon | `add_label_with_icon` big | Yes |
| Text, small text | `add_textbox`, `add_smalltext` | Text only |
| Button with a tone | `add_custom_button` with colors | `Tone`, used by the cards |
| Tabs | `add_custom_button` in a row, `add_custom_break` | A list of buttons |
| Item slots | `add_button_with_icon`, `END_LIST` | No |
| Row with icon | `add_label_with_icon`, `..._button` | `Entry`, without a button |
| Progress | `add_progress_bar` | Becomes text |
| Notice | Colored text | Yes |
| Number, text | `add_text_input` | Yes |

## Motion

Lengths from the assignment. **All of it is PROTOTYPE_ONLY**: no control for the timing of a
dialog is known, and sending dialogs again to imitate motion is ruled out. In the client
every effect becomes a plain change of state, so no meaning may depend on it.

| Effect | Time | In the client |
|---|--:|---|
| Dialog opens | 180 ms | The client's own, unknown |
| Change of page | 180 ms | New content |
| Button pressed | 80 ms | The client's own |
| Progress fills | 350 ms | Final value |
| Offer changed | 200 ms | Yellow frame and a sentence |
| Purchase stored | 300 ms | Green sentence |
| Error | 180 ms | Red sentence |

The board honors `prefers-reduced-motion` and has a switch.

## Rules for behavior

- A change of an offer takes back **both** acceptances, and the changed item is marked.
- A dialog shows what is stored, never what is hoped for.
- A button that spends something disappears with the click. The server still has to refuse the
  second one, which `kelp_server::dialogs` does with single-use tokens.
- Prices are shown together with what is left afterwards. A pack that is too expensive says
  how much is missing.
- An empty or closed screen says why.

## Checked

In Chromium, by clicking: the complete trade and a purchase in all three concepts, 20 states
in both modes and at two widths with a name of 45 characters (80 boards). No overflow, no
script error, every button at least 44 pixels high, one purchase for two clicks. The largest
markup has 1,207 bytes. Not checked: a stock client.
