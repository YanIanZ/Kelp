# Colors of a player

Part of feature W20, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Hair and eyes need the switch for blocks.

- **Skin:** the options of the client send `action|setSkin` with one of eight tones. Any other number
  is ignored.
- **Hair:** Red, Green, Blue and Black Hair Dye, used on oneself in front of a Bathtub. Each use makes the
  hair a little more like the dye, and sixteen make it whole. Shampoo washes it out in steps twice as big.
- **Eyes and pupils:** Eye Drops and Contact Lenses in the same four colors, in front of a Bathroom
  Mirror, with a cleaning solution for each.

`/find dye` lists all of it. The Mirror costs 40 gems. Colors stay with the account, stored beside the
clothes. A potion that colors the skin goes before them while it lasts, and so does a Ninja Mask.

Clients get the skin in `OnSetClothing`, and pupils, hair and eyes in bytes 12, 48 and 52 of packet
kind 20. A zero there means the ordinary color. The dye leaves the bag first and the color is stored
after it, so a crash in between can cost one use.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Ten more tones for those who paid | Eight for everyone | There are no payments |
| Dyeing can drop a seed or gems | It only colors | Dyeing back and forth would make gems |
