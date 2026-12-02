# Themelios

Themelios ports the original table-driven RA Arena Lua Iron to the C++20 v2 process protocol.

- Macro adjusts the opening, ore/no-ore expansion economics, production, factory recovery, power margins, and repairs to faction, country offers, resources, and visible threats — including forward France Grand Cannon coverage, Iraq Desolator/V3 unlocks, and Korea Black Eagle wing scaling. Tactics handles perimeter defense, narrow-route Desolator layering (coordinating spacing with shared `Deployment` without duplicate toggling), Grand Cannon / GGI cover, focus fire, and searching for the remaining opponents.
- Air wings stage outside anti-air coverage and detour around remembered batteries. Pad aircraft synchronize multi-plane volleys, favor low-AA flank targets, and reserve expected damage while in flight. Ships use connected water to patrol, screen against aircraft, and bombard reachable coastal targets.
- Specialists handle transport threats, engineering lifts and repairs, IFV gunners, garrisons, and miner cash-out through the public v2 actions.

Sortie turnaround comes from flight distance and command history. Boarding, unloading, and observed unit presence inform transport and IFV state. The miner uses published cargo when available and time spent on ore otherwise.

Stage the C++ version with `tools/stage-cpp-sparring.py`. [Reproduction guide](<../../../docs/sparring-deployment.md>)
