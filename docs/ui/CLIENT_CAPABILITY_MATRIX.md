# What the client can draw

Client 5.63 on macOS is the one in use. "Seen" means that the owner used a Kelp dialog with
this control in it. "In Wureta" means that its source sends the control, which shows the
form of the command but not how it looks. **Nothing in the last group may be used for
something important before it was seen.**

| Control | Uses in Wureta | State |
|---|--:|---|
| `set_default_color`, `set_bg_color`, `set_border_color` | 1,611 | Sent by Kelp, look not recorded |
| `add_label_with_icon`, `add_textbox`, `add_spacer`, `end_dialog` | 5,092 | Sent by Kelp, look not recorded |
| `add_text_input`, `add_button` | 2,054 | Sent by Kelp, look not recorded |
| `add_smalltext`, `add_quick_exit` | 1,992 | In Wureta |
| `add_button_with_icon`, `END_LIST` | 1,286 | In Wureta |
| `add_checkbox`, `add_checkicon` | 735 | In Wureta |
| `add_custom_button` with colors, `add_custom_break`, `add_custom_margin` | 419 | In Wureta |
| `add_item_picker`, `add_player_picker` | 134 | In Wureta |
| `add_progress_bar` | 28 | In Wureta |
| `add_image_button`, `add_banner` | 50 | In Wureta. Own pictures need delivery through Nemo |
| `add_tab_button`, `start_custom_tabs` | 23 | In Wureta |

Uses count the source of all functions that build a dialog, so a shared function counts
more than once.

Not possible as far as known: panels inside panels, two columns of text, gradients, own
fonts, timing, scripts.

Next: a dialog that shows every control with its name, which the owner opens once in the
client and photographs.
