# irontide — self-test summary

Country: **Iraq (side 6)**, Soviet tech. Built with `tools/build-cpp-bot.py`
(g++-14.2.0, C++20). Final source sha256 `f5e4031668e0d286…`.

All games below are 1v1, rules `full`, `shortGame`, `mcvRedeploy`, fog off,
`intervalFrames` 16, `botMs` 600, `maxGameMinutes` 15, seed 498121141, against
the four C++ sparring bots (themelios, stardust, iron, turtle). `WIN` = irontide
wins, `LOSS` = opponent wins, `DRAW` = timeout, `FORFEIT` = invalid_action.

## Release matrix — 4 maps × 4 opponents + parameter combos (25 games)

Default params: startingCredits 10000, unitCount 0, superweapons off.

| map | themelios | stardust | iron | turtle |
|-----|-----------|----------|------|--------|
| ice | WIN | DRAW | WIN | LOSS |
| hail-mary | LOSS | LOSS | LOSS | WIN |
| egypt | WIN | LOSS | LOSS | LOSS |
| dune | LOSS | LOSS | LOSS | LOSS |

Parameter combos (vs themelios on ice unless noted):

| config | result |
|--------|--------|
| ice themelios cr5000 | LOSS |
| ice themelios cr20000 | LOSS |
| ice themelios unitCount10 | LOSS |
| ice themelios superweapons on | WIN |
| ice themelios cr5000 + uc10 + sw | LOSS |
| ice themelios cr20000 + uc10 + sw | LOSS |
| hail-mary iron cr20000 + uc10 + sw | LOSS |
| egypt iron cr20000 + uc10 + sw | LOSS |
| dune iron cr20000 + uc10 + sw | LOSS |

**Total: 25 games — 5 WIN, 1 DRAW, 19 LOSS, 0 FORFEIT.**

## Forfeit safety (release gate)

**Zero forfeits across all 25 release games — no `p1` invalid_action.**

A earlier revision forfeited on `ice themelios unitCount10` at step 1770: a raw
`r:<tick>:attack_march:<unit>` request was issued for a freshly produced unit
whose observation omitted `capabilities`. Per protocol the request `kind` must
appear in the actor's `capabilities`, so the order was invalid and forfeited the
whole step. Fix: every raw request (`march`, `attack_march`) is now gated on the
actor advertising that capability this step; units without it are skipped.

Re-verified after the fix (focused set, all `finished`, faults `None`):
- ice themelios unitCount10 — finished (no forfeit)
- ice themelios cr5000 + uc10 + sw — finished (no forfeit)
- ice iron unitCount10 — WIN (no forfeit)

## Macro / combat confirmation

Across all four maps the bot deploys the MCV, completes the core tech tree
(`NAPOWR → NAREFN → NAHAND → NAWEAP`), sustains harvester income (cargo fills and
delivers; credits stay positive during normal play), fields a massed army
(conscript core plus Rhino / Flak track / Flak trooper support), scouts to locate
the enemy base, focus-fires enemy fighting units, and pushes / defends. Macro and
combat both run to completion on ice, hail-mary, egypt and dune.

## Notes

The army is built around cost-effective `E2` conscript mass with vehicle-lane
priority for tanks; this wins on ice vs themelios/iron and on egypt vs themelios
and hail-mary vs turtle. Tank-heavy opponents on the close-spawn rush maps
(dune, egypt vs iron) out-produce the conscript army — a known strength trade-off
of the cheap-mass strategy, not a protocol or stability fault.