# Overmind — C++20 Yuri AI Bot for RA Arena (VERA20K)

**Overmind** is a standalone C++20 AI bot built for Red Alert 2: Yuri's Revenge under the RA Arena VERA20K 1v1 ladder (`protocolVersion: 2`, `observationFormat: "view-v3"` via `ra_arena_bot.hpp`).

- **Country**: Country `9` — **Yuri (`YuriCountry`)** (`"sides": [9]`)
- **Language / Standard**: Portable ISO C++20 (zero external dependencies, zero platform-specific headers, verified warning-free under `-Wall -Wextra -Wpedantic -Wshadow` and audited for MSVC `/std:c++20 /O2 /MT /EHsc /utf-8 /Zc:__cplusplus`)
- **Runtime Footprint**: ~10 MiB RSS, `< 20 ms` p99 CPU per step (vs. 256 MiB / 600 ms limits), zero file I/O, zero networking, zero subprocesses

---

## Architecture

| File | Responsibility |
| --- | --- |
| `bot.json` | Submission metadata (`language: "cpp"`, `sides: [9]`, 4 translation units). |
| `main.cpp` | Protocol v2 entry point (`ra_arena::run` with `binary_map_knowledge = true` for compact `VIEW3` binary observations). |
| `common.hpp` | Core structs, unit/building classifiers, capability bitmasks, and `OrderBook` — enforces `maxOrdersPerStep`, 14.8 KiB reply byte ceiling, per-unit uniqueness, per-production-lane uniqueness, per-placement-category uniqueness, 1 superweapon per step, and 1 wall sell per cell. |
| `world.hpp` / `world.cpp` | Persistent 512x512 map memory (`base_kind`, `res_flags`, `blocked_flags`, `vis_tick`), stride-2 explored/passable spatial index, 16x16 sector shroud-frontier sweeper, greedy ore/gem patch clustering, enemy faction/country/tech/threat tracking, `home_crisis` vs. `base_crisis` separation, War Factory rollout footprint detector, and `safe_nav_cell` / `nearest_visible_cell` / `pick_visible_shroud_frontier` validators. |
| `economy.hpp` / `economy.cpp` | Full Yuri macro engine: MCV deployment & unblock, exit-corridor-aware placement scoring, exact power-drain projection + same-tick `StepBudget` tracking (preventing simultaneous power blackouts and duplicate harvester queues), instant selling of Yuri-Prime-stolen enemy base buildings, anti-starvation cancel/lifeline recovery, matchup-adaptive unit production, and non-intrusive Slave Miner (`SMIN`) idle-recovery logic. |
| `combat.hpp` / `combat.cpp` | Tactical & strategic combat: visibility-validated superweapons (`PsychicRevealSpecial`, `PsychicDominatorSpecial`, `GeneticMutatorSpecial`, `ForceShieldSpecial`), neutral tech-building Engineer capture & throttling, early Initiate garrisoning and compass scouting, wolfpack Floating Disc (`DISK`) power-drain strikes, role-specific focus-fire targeting (`YTNK`, `LTNK`, `YURI` + Psychic Wave `deploy`, `MIND`, `TELE`, `YURIPR`, `VIRUS`, mind-controlled enemy units), turret-anchored defensive leash, and cohesive army pushes. |

---

## Core Yuri Strategy

1. **Fast Multi-Miner Opening**: `YAPOWR -> YAREFN #1 -> YABRCK -> YAWEAP -> YAREFN #2 -> NAPSIS -> YAPSYT #1 -> YAREFN #3 -> YATECH`. Exploits Yuri's `$1500` Slave Miners and instant 5-slave harvesting while keeping `projected_net_power` strictly positive (accounting for `YAPSYT` 100, `YATECH` 100, `NACLON` 200, `YAPPET` 200, `YAGNTC` 200).
2. **Matchup-Adaptive Ground Core**:
   - vs. **Allied / Air / Infantry / Desolators / Drones**: `3 YTNK : 2 LTNK` + early `YAGGUN` to shred Rocketeers (`JUMPJET`), Black Eagles (`BEAG`), Guardian GIs (`GGI`), GIs (`E1`), Dogs, and IFVs.
   - vs. **Soviet**: `1 YTNK : 1 LTNK` anchored by forward `YAPSYT` and early `YURI` Clones to swing heavy tank (`HTNK`/`APOC`) battles.
   - vs. **Yuri Mirror**: `2 LTNK : 1 YTNK` (shifting to `1:1` if Discs appear) with `VIRUS` snipers and `YAPSYT`.
3. **Tier 3 Yuri Deathball**:
   - **Floating Disc Wolfpacks (`DISK`)**: Stage until 3+ Discs (or 2+ paired with a ground push), then drain enemy Power Plants to shut down `GTGCAN` / `ATESLA` / `TESLA` / `NASAM` / `NAFLAK` before eliminating Superweapons, ConYards, and War Factories.
   - **Mastermind (`MIND`) + Magnetron (`TELE`) + Yuri Prime (`YURIPR`) + Cloning Vats (`NACLON`)**: Magnetrons out-range Grand Cannons, Tesla Coils, Prism Towers, and garrisoned buildings; Masterminds & Yuri Clones convert enemy armor; Yuri Prime mind-controls enemy base structures which `EconomyAI` immediately sells for permanent removal + cash.
4. **Superweapon Mode (`superweapons: true`)**: Automatically detects enabled superweapons, prioritizes `YAPPET` (Psychic Dominator) and `YAGNTC` (Genetic Mutator) post-`YATECH`, protects ConYard/Superweapons with `ForceShieldSpecial`, and casts `PsychicRevealSpecial` strictly on currently-visible shroud-frontier cells to safely expand map vision.

---

## Protocol & Engine Safety Guarantees

- Never sends `attack_move_target` or `enter` on `YAPOWR`; uses verbatim offered `attack` actions when in range and `r:<tick>:attack_march` / `r:<tick>:march` to guaranteed on-map `safe_nav_cell` targets.
- Never issues commands to `SLAV` units or to newly spawned ground vehicles while inside a friendly War Factory rollout box (`[wx-1..wx+3, wy-1..wy+2]`).
- Every cell-targeted `superweapon` request is verified via `cell_visible_now` (`nearest_visible_cell` / `pick_visible_shroud_frontier`), eliminating `engine_validation` forfeits.
- No exploits (no clone grinding, self-infiltration, fake-selling own ConYard, or out-of-bounds actions).
