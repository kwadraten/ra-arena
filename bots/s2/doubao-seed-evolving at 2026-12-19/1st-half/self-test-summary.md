# strike self-test summary

## Submission

- Side: Germany (`3`).
- C++20, standard library only; uses the supplied `ra_arena_bot.hpp` SDK.
- No file, network, subprocess, background-thread, or cross-match persistence use.
- Unified build verified with `python3 tools/build-cpp-bot.py --bot bots/strike --out <new-dir>` using g++ 13.3.0.

## Local matches

Development tests used VERA20K 0.5.0 headless lockstep, JSON Lines v2, `unitCount=0`, `startingCredits=10000`, `superweapons=true`, `crates=false`, `mcvRedeploy=true`, `shortGame=true`, 16-frame decisions, 600 ms bot CPU budget and 108000-frame / 40-minute limits where long matches were run. The four maps and modes were exercised:

- `XMP32S8.MAP` / `yr:battle`
- `TOUROFEGYPT.MAP` / `yr:meatgrind`
- `XTsunami.MAP` / `yr:navalwar`
- `XMP10S4.MAP` / `yr:megawealth`

Opponents included native medium, native brutal, native Vera, Ares and Vanguard. Different starting waypoints were exercised through the test lineup. Most diagnostic runs used `trace=own` or `none`; final protocol checks used production-like settings except the mandatory local `--allow-unsandboxed-cpp` flag. These are unranked development results, not official evaluation scores.

## Observed coverage

- MCV deployment, power/barracks/refinery/war factory/radar construction and ready-building placement.
- GGI/engineer infantry, `TNKD`/`MTNK`/`FV` ground vehicles, `ORCA` where available, and `DEST`/`AEGIS`/`LCRF` naval candidates where offered.
- Megawealth skips refinery construction, seeks oil derricks, and uses limited ground/naval production.
- Movement, attack-move, visible-target attacks, harvesting, repairs, defense production and transport orders were exercised.
- Recent four-mode smoke matches completed their configured frames or engine result with `invalid=0`, no recorded forfeit, protocol error, crash, or bot timing fault. Earlier experimental transport/action issues found by tests were corrected before the final build.

## Known limitations

Win rate against the strongest sparring bots remained below the desired level in local tests. In particular, long matches can still reach the frame limit, and pathfinding, amphibious assaults, late-game base relocation and building cleanup need further improvement. No official ranked result is claimed.
