# Documentation

Start with the [README](../README.md) for an overview and a first run.

## Operating

| Document | Content |
|---|---|
| [Building](../BUILDING.md) | Toolchain, server and network helper |
| [Configuration](../CONFIGURATION.md) | Settings and item downloads |
| [Deployment](../DEPLOYMENT.md) | Requirements, WireGuard, systemd |
| [Listener](LISTENER.md) | Running the server, switches, isolated test client |
| [Migration](MIGRATION.md) | What is not taken over from the previous server |

## Design

| Document | Content |
|---|---|
| [Architecture](../ARCHITECTURE.md) | The running server and its boundaries |
| [Foundation architecture](engineering/ARCHITECTURE.md) | Modules, layers and decisions |
| [Persistence](engineering/PERSISTENCE_STATUS.md) | What is stored, when, and how it recovers |
| [Permissions](engineering/PERMISSIONS.md) | Roles and rights in worlds |
| [Protocol](PROTOCOL.md) | Packets and what has been verified |
| [Data boundaries](DATA.md) | Ownership of stored data |
| [Comfort](engineering/COMFORT.md), [gaps](engineering/COMFORT_GAPS.md) | Framework revision and open requests |
| [Nemo contract](engineering/NEMO_CONTRACT.md) | Interface to the login gateway |
| [Dependencies](engineering/DEPENDENCY_MATRIX.md) | Versions, sources and purpose |

## Security

| Document | Content |
|---|---|
| [Security policy](../SECURITY.md) | Reporting a vulnerability |
| [Security notes](engineering/SECURITY_NOTES.md) | Trust boundaries and limits by feature |
| [Transport](engineering/TRANSPORT_SECURITY.md) | Why other machines need WireGuard |
| [Public connections](engineering/PUBLIC_CONNECTIVITY.md) | What a public server would need |
| [Logins](AUTH.md) | Tickets, sessions and connection ownership |
| [Self-review](reports/SECURITY_REVIEW.md) | Findings of the author |

## Development

| Document | Content |
|---|---|
| [Contributing](../CONTRIBUTING.md) | Workflow, rules and license of contributions |
| [Handbook](HANDBOOK.md) | Building gameplay, with compiled examples |
| [Testing](../TESTING.md) | Test suites and what they cover |
| [Utilities](engineering/UTILITY_MATRIX.md) | State of each module |
| [Progress](engineering/FOUNDATION_PROGRESS.md) | Work on the foundation |
| [Features of Wureta](migration/WURETA_FEATURE_MATRIX.md) | What comes from the previous server, and in which order |
| [Kelp UI](ui/DESIGN_SYSTEM.md), [client](ui/CLIENT_CAPABILITY_MATRIX.md), [tracker](ui/DIALOG_REDESIGN_TRACKER.md) | Redesign of the dialogs |
| [Rewrite](rewrite/PROGRESS.md) | Milestones R0 to R20, coverage, Comfort 1.8 and `.kwrld` |
| [Signs](rewrite/SIGNS.md), [boards and mailboxes](rewrite/BOARDS.md), [doors](rewrite/DOORS.md), [blocks that act](rewrite/ACTING_BLOCKS.md), [dice](rewrite/DICE.md), [blocks that hold goods](rewrite/CASES.md), [vending machines](rewrite/VENDING.md), [storage boxes](rewrite/STORAGE.md), [providers](rewrite/PROVIDERS.md), [kitchen](rewrite/KITCHEN.md), [weather machines](rewrite/WEATHER.md), [locks](rewrite/LOCKS.md), [sewing](rewrite/SEWING.md), [chemistry](rewrite/CHEMISTRY.md), [forge](rewrite/FORGE.md), [silkworms](rewrite/SILKWORMS.md), [abilities of clothes](rewrite/ABILITIES.md), [colors of a player](rewrite/COLORS.md), [fishing](rewrite/FISHING.md), [battle pets](rewrite/PETS.md), [effects on players](rewrite/EFFECTS.md), [paint, glue and sprays](rewrite/DECORATION.md), [status, titles, notebook](rewrite/PERSONA.md), [missions](rewrite/MISSIONS.md), [mail](rewrite/MAIL.md), [anticheat](rewrite/ANTICHEAT.md) | Rules, packets and differences from Wureta |
| [Assignment R01 to R15](qa/IMPLEMENTATION_STATE.md), [sounds](qa/audio-qa.md) | What is done, what is next, and evidence |
| [Items on the ground](rewrite/GROUND.md) | Rules, storage, packets and differences from Wureta |
| [Handoff](engineering/SESSION_HANDOFF.md) | Where work stopped and what is next |

## Release state

| Document | Content |
|---|---|
| [Roadmap](../ROADMAP.md) | Versions and release gates |
| [Changelog](../CHANGELOG.md) | Changes |
| [Foundation audit](reports/FOUNDATION_AUDIT.md) | Current state and what blocks 0.9.0 |
| [Blockers](BLOCKERS.md) | Evidence required before a public release |
| [Qualification 0.9.1](qa/QUALIFICATION_0_9_1.md), [client checklist](qa/MANUAL_CLIENT_CHECKLIST.md) | Checks that need a person |
| [Observations](qa/OWNER_OBSERVATIONS.md) | What the owner can record next |
| [Performance](reports/PERFORMANCE_BASELINE.md), [history](reports/PERFORMANCE_HISTORY.md) | Measurements |

`reports/` holds dated records. They describe the state on their date and are not updated.
Pull requests #1 to #4 mentioned there belong to an earlier repository. Their commits are
part of this history.
