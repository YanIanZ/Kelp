# Events and the calendar

R08, written on 2027-01-01. State: verified by programs, not seen in a stock client.

`/events`, or the button in `/missions`, lists what runs, what comes and what is over. An event has
goals, such as blocks to break. Everyone takes part without signing up.

| Command | Who | What it does |
|---|---|---|
| `/events`, `/event show N` | everyone | The calendar, and one event with own counts, rewards or results |
| `/event claim N` | everyone | Takes a reward |
| `/event plan PACK HOURS PRIORITY [START]` | `event.plan` | Adds an event. `START` is like `2027-01-31 18:00`, or now |
| `/event cancel N` | `event.plan` | Takes it out. Nobody gets a reward, and other events go on as they are |
| `/event zone +07:00` | `event.plan` | The zone in which times are read and written |
| `/event use PACK VERSION`, `/event back PACK` | `event.plan` | Another version of a pack, and the one before it |

Operators have `event.plan`.

## Rules

- **Time:** an event runs from its first moment to right before its last. Times are stored in UTC, so
  another zone moves no event. Numbers of events are never used again.
- **At the same time:** events do not add up. For experience and for the weather, each on its own,
  the highest priority decides, then the one that began earlier, then the lower number. Counts go
  to all of them. The same pack cannot run twice at once.
- **Weather:** that of an event comes before the [machine](WEATHER.md) of a world. The machine is not
  touched, and its weather is back when the event is over.
- **Goals:** broken blocks, harvested trees and fish, once they are stored. Buying, selling and
  planting do not count, because they can be done and undone without end.
- **Results:** made once, when the event is over. Whoever reached all goals gets the gems of the
  pack, and the first ones more. If the server was off, it closes the event when it starts again,
  with the same result.
- **Rewards:** can be taken for 14 days after the end, never before. They are paid once, with a fixed
  key in the ledger, and only after the results are stored.
- **News:** the beginning, the last ten minutes and the end are told once, also after a restart.
  Whoever comes later sees the weather and the calendar, without a fanfare.
- **Limits:** 16 open events of at most 60 days, and the results of the last 24.

Counts are written every five seconds, so a crash can cost these seconds, never a reward.

## Packs

A pack is one version of what an event is about, and never changes. Kelp has `harvest-week` in two
versions and `rain-watch`, which needs the item file of the client for its weather. `KELP_EVENT_PACKS`
names a directory with more, one JSON file for each version:

```json
{ "id": "ditch-day", "version": 1, "name": "Ditch Day", "about": "Dig ditches.",
  "goals": { "break": 100 }, "gems": 40, "places": [50, 20], "experience": 120, "weather": 932 }
```

Goals are `break`, `harvest` and `fish`. `weather` is the item number of a weather machine. The server
does not start with a pack that refers to something unknown, or gives more than 1,000 gems to
everyone or 5,000 to a place. Changing the version of a running event keeps its counts.

## Different from Wureta

Names, goals, numbers and texts are Kelp's own. Wureta multiplies gems and experience with switches
of its owner and keeps several event lists in files. Here there is one calendar, and gems are not
multiplied, since those of trees are decided long before an event begins.

No sound is sent for news. Nobody has heard yet which one fits, see [audio](../qa/audio-qa.md).
