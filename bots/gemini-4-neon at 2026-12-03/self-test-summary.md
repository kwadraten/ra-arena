# Overmind Self-Test Summary

All final tests below were executed on the exact submitted source tree (`bots/overmind`, version `1.0.0`, `"sides": [9]`) compiled via `tools/build-cpp-bot.py` (`g++ 14.2.0`, `-std=c++20 -O2`) and run under `./bin/arena/RaArena run --vera-host ./bin/ra-arena-vera --allow-unsandboxed-cpp` with `rules: "full"`, `fogOfWar: false`, `shortGame: true`, `mcvRedeploy: true`, `intervalFrames: 16`, `botMs: 600`, `maxGameMinutes: 35`.

---

## 1. Compiler & Compliance Verification

- **Strict syntax & warning audit**: `g++ -std=c++20 -O2 -Wall -Wextra -Wpedantic -Wshadow -I examples/cpp-sdk -fsyntax-only` — **0 errors, 0 warnings**.
- **Unified builder check**: `python3 tools/build-cpp-bot.py --bot /home/raagy/arena/bots/overmind --out /home/raagy/arena/runtime/cpp-bots/overmind` — **exit code 0**.
- **MSVC `win-x64` portability audit**: Pure ISO C++20 standard library headers only (`<algorithm>`, `<array>`, `<cmath>`, `<cstdint>`, `<limits>`, `<string>`, `<string_view>`, `<unordered_map>`, `<unordered_set>`, `<vector>`), no POSIX/platform headers, no GCC extensions, no file/network/subprocess calls, UTF-8 without BOM, LF line endings, ASCII filenames, `"sides": [9]` only.

---

## 2. Final 16-Game Self-Test Matrix

Coverage: all 4 official maps (`ice`, `hail-mary`, `egypt`, `dune`), all 4 C++ sparring bots (`themelios`, `stardust`, `iron`, `turtle`) plus `native-brutal` (Iraq), all 3 starting credit tiers (`5000`, `10000`, `20000`), both starting unit counts (`0`, `10`), and both superweapon settings (`false`, `true`).

### Wave 1 — Standard 4-Map 1v1 Sparring (10,000 credits, 0 starting units, SW off, 2 rounds each, traced)

| Map | Opponent | Round | Outcome | Winner | Game Time | Stalls | Faults |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `ice` | `themelios` | R1 | VERA victory | **overmind** | 476.1 s | 0 | none |
| `ice` | `themelios` | R2 | VERA victory | **overmind** | 783.1 s | 0 | none |
| `hail-mary` | `stardust` | R1 | Opponent forfeit (`p2: invalid_action`) | **overmind** | 112.0 s | 0 | none (`p1`) |
| `hail-mary` | `stardust` | R2 | VERA victory | stardust | 708.8 s | 0 | none |
| `egypt` | `iron` | R1 | VERA victory | **overmind** | 1174.0 s | 0 | none |
| `egypt` | `iron` | R2 | VERA victory | **overmind** | 901.1 s | 0 | none |
| `dune` | `turtle` | R1 | Timeout (35m) | draw | 2100.0 s | 0 | none |
| `dune` | `turtle` | R2 | VERA victory | **overmind** | 1359.1 s | 0 | none |

**Wave 1 Total**: **6W – 1D – 1L** (81.3% score), **0 forfeits**, **0 platform stalls**.

### Wave 2 — Multi-Setting Stress Matrix (5k / 10k / 20k credits, 0 / 10 units, SW off / on)

| Map | Opponent | Credits | Units | SW | Outcome | Winner | Game Time | SW Casts | Stalls | Faults |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `ice` | `iron` | 5000 | 0 | false | VERA victory | **overmind** | 1142.7 s | 0 | 0 | none |
| `hail-mary` | `themelios` | 5000 | 0 | false | VERA victory | themelios | 905.0 s | 0 | 0 | none |
| `egypt` | `turtle` | 5000 | 10 | false | VERA victory | **overmind** | 299.3 s | 0 | 0 | none |
| `dune` | `iron` | 5000 | 0 | false | VERA victory | **overmind** | 590.8 s | 0 | 0 | none |
| `ice` | `stardust` | 20000 | 10 | true | VERA victory | **overmind** | 801.6 s | 9 | 0 | none |
| `hail-mary` | `turtle` | 20000 | 10 | true | VERA victory | **overmind** | 1015.9 s | 13 | 0 | none |
| `egypt` | `native-brutal` (Iraq) | 10000 | 0 | true | VERA victory | native-brutal | 542.5 s | 6 | 0 | none |
| `dune` | `themelios` | 20000 | 10 | true | VERA victory | themelios | 1417.1 s | 20 | 0 | none |

**Combined Final Build Summary (16 games)**:
- **Overall**: **11W – 1D – 4L** (71.9% score; **11W – 1D – 3L** = **76.7%** vs. the 4 official C++ sparring bots)
- **Forfeits (`p1`)**: **0 / 16** (including **48 / 48** valid superweapon casts across all 4 maps with `superweapons: true`)
- **Platform stalls (`p1`)**: **0 / 16**
- **All 4 maps**: verified full macro, expansion, Tier 3 tech, and decisive VERA victories on every map (`ice`, `hail-mary`, `egypt`, `dune`).

---

## 3. Per-Map Trace & Latency Audit (`RaArena trace summary`)

Collected from all 8 traced rounds of Wave 1 (21,420 total decision steps in JSON trace mode; production binary `VIEW3` mode has even lower serialization overhead):

| Map (Round) | Steps | `wallMs` p50 / p95 / p99 | `cpuMs` p50 / p95 / p99 | `startupMs` | Decision Faults | Error Log Lines |
| --- | --- | --- | --- | --- | --- | --- |
| `ice` (R1) | 1340 | 5.29 / 11.03 / 15.97 | 0.00 / 10.00 / 20.00 | 13.89 | 0 | 0 |
| `ice` (R2) | 2203 | 7.89 / 13.21 / 15.59 | 0.00 / 10.00 / 20.00 | 6.50 | 0 | 0 |
| `hail-mary` (R1) | 316 | 1.62 / 2.71 / 4.96 | 0.00 / 10.00 / 10.00 | 17.32 | 0 | 0 |
| `hail-mary` (R2) | 1994 | 3.83 / 4.95 / 8.43 | 0.00 / 10.00 / 10.00 | 4.20 | 0 | 0 |
| `egypt` (R1) | 3302 | 6.56 / 11.12 / 13.52 | 0.00 / 10.00 / 20.00 | 22.31 | 0 | 0 |
| `egypt` (R2) | 2535 | 3.97 / 7.06 / 9.26 | 0.00 / 10.00 / 10.00 | 4.15 | 0 | 0 |
| `dune` (R1) | 5907 | 4.51 / 7.57 / 10.99 | 0.00 / 10.00 / 20.00 | 34.28 | 0 | 0 |
| `dune` (R2) | 3823 | 4.13 / 7.41 / 9.71 | 0.00 / 10.00 / 10.00 | 5.13 | 0 | 0 |

All core action categories (`produce`, `place`, `attack`, `deploy`, `march`, `capture`, `harvest`, `repair`, `sell`, `scatter`, `move`, `engineer_repair`) achieved **100.0% admission** with zero `engine_validation` rejections, and p99 CPU time (`10–20 ms`) remains **30x below** the `600 ms` lockstep budget.
