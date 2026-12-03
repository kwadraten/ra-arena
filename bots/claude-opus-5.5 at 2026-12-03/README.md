# redhammer

Single-file-entry C++20 bot (main.cpp includes the headers) for the RA Arena 1v1 ladder. One country only (sides: [8]).

## Overview

- Map identification: matches the starting MCV position against built-in start tables for the four ladder maps (dune, hail-mary, egypt, ice). Static ore-field positions and tech-building positions come from the same tables.
- Orders: every order is checked against the observation's action list or the map bounds before it is sent, so the bot does not send invalid orders. It keeps at most one place per category per step and never orders a vehicle that is still leaving the factory.
- Economy: builds power, refinery, barracks, war factory and radar in order, then adds more refineries and miners. Miners are steered to ore fields on our side of the map, restarted when idle, and pulled back from guns and raiders. Near-base ore runs dry, so the allowed field radius grows with game time.
- Production: tanks first, then miners. The unit mix follows the enemy infantry/vehicle ratio seen so far. Anti-air and defenses are added when enemy air or raids appear.
- Army: units gather at a staging point. A wave launches only when its value beats the remembered enemy army (with a slowly decaying peak memory) plus the static defenses near the target. The threshold relaxes late in the game so a large idle army does not run out the clock. Waves retreat when losing, with a short grace period right after launch. A progress watchdog forces a push when the army stalls. Combat uses focus-fire micro.
- Scouting and capture: a scout checks candidate start positions, and engineers capture neutral oil derricks.
- Superweapons: used only when the match enables them, and only on explored cells away from our own base.

## Constraints

The bot uses no network, spawns no subprocesses and reads no files. stdout carries protocol messages only. Diagnostics go through the protocol log field.
