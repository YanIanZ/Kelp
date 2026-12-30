# Where Kelp differs from Wureta on purpose

| Feature | Wureta | Kelp | Reason |
|---|---|---|---|
| Broken block | Leaves nothing but its seed if something lies near it already | Leaves the same as elsewhere | See [the ground](../rewrite/GROUND.md#what-a-broken-block-leaves) |
| Store | Sells chosen packs | Sells every block for more than its gems are worth | Buying and breaking must not pay |
| Items on the ground | | | See [the ground](../rewrite/GROUND.md) |
| Damage | Heals 30 seconds after the first punch at the earliest | Heals after the last punch, by the time of the item file | Clients draw cracks by that time |
| Rights | Checked before a punch | Checked for each punch, and again when the edit is stored | Rights can change in between |
| Buttons for missing features | - | Shown, and answer that the part is not here yet | The owner wants the menu to look the same |
| Trade, last question | Closing it does nothing | Closing it cancels the trade | Nobody waits for an answer that never comes |
| Trade, room in the bag | Counts places that become free | Needs room before anything leaves the bag | Everything moves at once or not at all |
| Clock runs back | A tree gets a negative age | The tree is as young as when it was planted | |

Chances for seeds, amounts of fruit and rules for mixing are the same as in Wureta. They were
read there and written new.
