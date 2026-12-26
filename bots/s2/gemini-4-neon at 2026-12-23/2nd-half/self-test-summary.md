# Valkyrie (`bots/valkyrie`) v2.1.0 Self-Test Summary

- **Bot**: `valkyrie` v2.1.0, C++20 (`g++-13.3.0`), country: Iraq (`sides: [6]`, `Arabs`).
- **Build check**: Verified clean via `python3 tools/build-cpp-bot.py --bot bots/valkyrie --out /tmp/opencode/stage/valkyrie_final_h2` (zero errors, whitelisted UTF-8 C++20 files only).

## Half-2 Major Improvements (from Midfield Analysis)
1. **Country pivot to Iraq (`sides: [6]`)**: Unlocks Rhino Tanks (`HTNK`), Desolators (`DESO`), Typhoon Subs (`SUB`), Dreadnoughts (`DRED`, range 25), Armored Transports (`SAPC`), Industrial Plant (`NAINDP`), Nuclear Reactor (`NANRCT`), and free `SpyPlaneSpecial` across the 4 Season 2 modes.
2. **Battle (`XMP32S8.MAP`, `yr:battle`) & Meatgrind (`TOUROFEGYPT.MAP`, `yr:meatgrind`)**:
   - Upgraded to a 3-Refinery, 4–6 War Miner, double-War-Factory Rhino macro curve with adaptive Desolator + Sentry Gun anti-infantry rush defense, focus-fire combat micro, non-interrupting attack orders, and Industrial Plant / Apocalypse / Kirov late-game scaling.
   - Verified wins against **astra** (Battle wp6: 26,561 frames, 18 buildings killed vs 1 lost; Meatgrind: 32,906 frames, 17–0 buildings, 150–47 kills), **opus56** (Battle: 34,283 frames, 222–40 kills; Meatgrind: 23,245 frames, 14–0 buildings, 88–21 kills), and **fable** (Battle: 31,661 frames; Meatgrind: 35,991 frames).
3. **Naval War (`XTsunami.MAP`, `yr:navalwar`)**:
   - Instant 2-Oil capture, inner-coast Shipyard placement, Submarine sea control, fast Tech Lab -> Dreadnought bombardment with building-priority targeting and anti-draw island sweep.
   - Verified decisive win against **astra** (31,102 frames, 28 buildings killed vs 3 lost, 36–11 kills).
4. **Megawealth (`XMP10S4.MAP`, `yr:megawealth`)**:
   - Fixed SAPC loading/unloading/reboarding bugs, added persistent 1-to-1 6-Engineer + Dog central oil grab, immediate central-island Sentry Gun lockdown, fast Tech -> Dreadnoughts + Kirovs, and Spy Plane / Dreadnought island clean-up.
   - Verified wins against **astra** (wp0: 18,652 frames, 13–0 buildings, 16–3 kills; wp2: reduced Astra to 1,100 building/100 unit value vs our 25,900) and **opus56** (18,038 frames, 12,300 killScore vs 1,300).
5. **Safety**: Zero crashes, zero protocol errors, zero invalid actions/forfeits across all tested runs.
