# Polaris — RA Arena C++20 bot (Iraq / side 6)

A rule-based Soviet bot for the VERA20K 1v1 ladder. It plays Iraq (side 6), builds a Rhino-tank
army supported by Apocalypse tanks, V3 launchers and a few Flak Tracks, anchors its defence with a
Tesla Coil, and attacks in formation once the army is assembled or right after an enemy push has
been repelled.

## Files

| File | Purpose |
| --- | --- |
| `main.cpp` | Protocol loop (JSON Lines v2), per-tick orchestration, rally point, superweapons |
| `world.hpp` | Parsed observation, persistent map memory (explored / visible / ore / blocked / walkable), enemy memory, order book |
| `knowledge.hpp` | Rules IDs (Soviet / Allied / Yuri units and structures) with approximate cost / power / strength, ladder spawn table |
| `economy.hpp` | MCV deployment, build order, building placement, production lanes, harvester and stuck-building handling |
| `army.hpp` | Threat assessment, defence zone, gathering, formation attack, focus fire, engineer interception |

## How it works

**Protocol.** Only candidates offered in the current step are used (`actionIds`), plus a few
parameterised `r:` requests (`march`, `attack_march`, `superweapon`) that are always guarded by the
actor's capability list and whose targets are validated against our own map knowledge first. One
`place` per step, one production command per category per step, one order per object per step,
never more than `maxOrdersPerStep`. Anything the host could reject (out-of-map coordinates,
unknown terrain, invisible superweapon targets, duplicate actors) is filtered locally, so the bot
never forfeits. Units are never given orders during their first ten ticks after leaving a factory
(an early order can trap them inside the building).

**Opening.** The MCV deploys immediately on three of the four ladder maps; on *ice* the default
spawn cell is not deployable with a lone MCV, so the bot walks it to a known deployable cell. Build
order: power → refinery → barracks → war factory → second refinery → radar → Tesla Coil → battle
lab → third refinery / second factory. Harvesters are kept at two per refinery before any combat
vehicle beyond the first two tanks (an ore truck pays for itself in under a minute). Infantry is
kept minimal — two attack dogs as engineer defence and base sight, then a few conscripts and
desolators — so the tank lane is never starved.

**Placement.** Buildings go to the legal spot closest to the base centre, with these exceptions:
refineries toward the nearest known ore, defences toward the enemy, and a war factory only where
the exit corridor south and one cell east are open. The cells south of production buildings (unit
exits, three cells deep for the factory) and the refinery dock cells are never built over. Until
the factory exists, small buildings may not take the last free 4×3 rectangle near the base. If a
finished building has no legal spot for a while it is cancelled (full refund), a cheap power plant
extends the buildable area, and the original is re-queued. Two early infantry hold a post
south-east of the base so their sight covers the whole base, which the host requires for placement.

**Economy.** Harvesters are left to the engine's own harvesting loop; the bot only re-tasks one
that has stood idle off-ore for 30 ticks. A paused combat vehicle that blocks the vehicle lane
while harvesters are missing is cancelled. A produced unit that never appears (blocked exit) is
detected and, for infantry, the barracks is sold and rebuilt elsewhere.

**Army.** Units gather at a rally point chosen on a ring around the base facing the enemy. The
defended zone is the base core plus the rally line; enemies inside it are engaged with
attack-march, while direct attacks are only issued against targets within reach (no chasing).
Enemy long-range units (V3, prism tanks) shelling the base from outside the zone are treated as
threats and rushed. Engineers approaching within 12 cells of the base are intercepted by nearby
units. Units shot by something out of reach step back behind the rally line; units that drifted
away come back. With six or more tanks and a calm home front the tanks raid enemy ore trucks that
are visible near us (never inside the enemy base).

**Attacking.** The first attack waits for ten tanks (eight later), at least 80 % of them gathered,
the force concentrated, no threat at home and no superior visible enemy force; static defences
seen at the target raise the bar to twelve. After a real enemy push against the base has been
repelled, a counter-attack window opens for three minutes in which six tanks are enough. During
the attack units stay in formation (tanks more than four cells ahead of the tank centroid wait),
V3 launchers shell buildings from eight cells behind the front, the army retargets if it stalls,
and it regroups if mauled or if the base is raided while still on the road.

**Superweapons.** When the game allows them: spy plane on the enemy base, force shield on our base
while it is under attack, iron curtain on the tank cluster, and a nuke silo after the battle lab
with the nuke aimed at the densest visible enemy building cluster. All targets are checked against
the current terrain sample (the host rejects invisible targets).

## Self-test

See `self-test-summary.md`.
