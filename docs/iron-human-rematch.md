# Iron vs Human REMATCH runtime (`runtime/hvi-iron-rematch`)

A ready-to-use, private-loopback-LAN rematch seat for the Iron bot, independent of
the existing `runtime/hvi-human` and `runtime/hvi-iron` pair, which were left
untouched. No game or controller was launched while preparing this.

## What was staged (2026-11-29)

1. `RaArena stage --out runtime/hvi-iron-rematch` — official staging from the
   licensed `runtime/yr` plus `runtime/upstream`. Runtime hash printed by the
   tool: `66e25247d7bd232a60c4b5f32aaf3b09aa5894248434882b6e6f968885dd038d`.
2. **Read-only shared assets via hardlinks.** Disk had ~9.3 GB free, so the
   stage copies alone would have fit, but the big archives are immutable
   YR 1.001 content. After verifying each staged copy was byte-identical
   (SHA-256) to `runtime/yr`, the copies of `*.mix`, `game.fnt`, `gamemd.exe`,
   `binkw32.dll`, `blowfish.dll` were replaced with hardlinks to `runtime/yr`,
   and `syringe.exe`, `ddraw.dll`, `cncnet-spawner.dll` with hardlinks to
   `runtime/upstream` — the same sharing pattern the arena already uses for
   seat runtimes (`fsutil hardlink list` confirms). ~673 MB reclaimed;
   nothing was copied blindly, every linked file was hash-verified first.
   These MIX archives are never written by the game (session state goes to
   per-runtime `spawn.ini`, `stats.dmp`, logs).
3. **LAN config carried forward** from `runtime/hvi-iron` byte-for-byte
   (SHA-256 verified identical): `spawn.ini` (`Iron` guest, `Host=No`,
   `Port=57411`, peer `Human` at `127.0.0.1:57410`, `GameSpeed=3`,
   `ShortGame=Yes`, `MCVRedeploy=No`, same `GameID`/`Seed` as the original
   private match) and `spawnmap.ini` = Tournament Map B, SHA-256
   `b3f2c481a80c23926906ffcd734b10e0f06820975664c4b29a1f4bcdbb51c9ca`
   (identical to `runtime/b2.map`).
4. **Online profile installed** through the supported CLI:

   ```powershell
   dotnet dotnet/Arena/bin/Release/net8.0/RaArena.dll online --game-dir runtime/hvi-iron-rematch --install
   ```

   Receipt at `runtime/hvi-iron-rematch/ra-arena-online-backup/install.json`,
   `ArenaBridge.dll` is a plain copy (no links) as the installer enforces.

## Verified artifacts

| Artifact | Value | Notes |
| --- | --- | --- |
| `runtime/native/ArenaBridge.dll` (newer build, 2026-11-29) | SHA-256 `a83c052ae11df9d35a87f0a7bd2b2c660b1f42928fb8fe1b1adbc4129d923ee5` | Matches the installed copy exactly; differs from the older bridge still installed in `runtime/hvi-iron` (`3dbba6e2…`). Rebuild with `native\build.cmd Release` if the native sources change again. |
| `bots/iron-packed.lua` (Iron bot) | SHA-256 `82850d9a17aec088cbd5f47f5b2a05ef559df53b1b075d5a70a48f08d7cca89a` | Includes the tested Nighthawk interception change. Rebuild with `python tools/pack-bot.py bots/iron --out bots/iron-packed.lua` and re-check the hash before play. |
| Host controller | `dotnet/Arena/bin/Release/net8.0/RaArena.dll` (built 2026-11-29, from current working-tree sources) | Invoke via `dotnet …/RaArena.dll`. |
| AOT Lua worker | `runtime/lua-workers/win-x64/LuaBotWorker.exe` (built 2026-11-29) | Used with `--lua-worker aot`. |

## Launching the two players (rematch session)

Prerequisites: close every process running from `runtime/hvi-iron-rematch`,
`runtime/hvi-iron`, and `runtime/hvi-human` first — do not run both Iron seats
at once (they share the same LAN ports in their carried-forward `spawn.ini`).
Choose a **fresh** output directory per session (`--out` must not exist);
the examples use `runs/human-iron-rematch-01`.

1. **Iron seat (bot, guest) — start the controller first.** It launches the
   staged runtime itself on a private desktop (`--launch`) and drives it at
   decision interval 16 frames, game speed 3, for a one-hour wall-clock cap:

   ```powershell
   $arena = 'dotnet/Arena/bin/Release/net8.0/RaArena.dll'
   dotnet $arena online --game-dir runtime/hvi-iron-rematch `
       --bot bots/iron-packed.lua --lua-worker aot `
       --interval-frames 16 --session-seconds 3600 --wait-seconds 90 `
       --launch --trace own --out runs/human-iron-rematch-01
   ```

   Notes:
   - The LAN is pure loopback (`127.0.0.1`, no tunnel/relay), so
     `--allow-online` is **not** required.
   - `--wait-seconds 90` is how long the controller waits for its seat; the
     Syringe instance is started immediately by `--launch`, so 90 s is ample.
   - `--session-seconds 3600` is the one-hour cap; on timeout the controller
     reports `timeout` and closes the process it launched.
   - The carried-forward `spawn.ini` already pins `GameSpeed=3`, which the
     controller adopts; both sides must keep the same file pair.

2. **Human seat — launch manually** from the existing untouched
   `runtime/hvi-human` (its `spawn.ini` is the matching host half:
   `Human` host on port 57410, same seed/GameID/map):

   ```powershell
   cd runtime\hvi-human
   .\syringe.exe .\gamemd.exe "--args=-SPAWN" "-i=CnCNet-Spawner.dll"
   ```

   That copy has no Arena bridge installed — it is the human's own game. The
   human plays in the windowed 800×600 instance; no interactive human game was
   started during this staging.

3. **Results.** When the session ends (terminal view, timeout, or Ctrl+C),
   the controller writes `runs/human-iron-rematch-01/session.json` plus
   `trace/round-1/p1-local.jsonl` (drop `--trace own` → `--trace none` to skip
   the large one-hour JSONL). Post-match analysis:

   ```powershell
   python tools/iron-objective-report.py runs/human-iron-rematch-01/trace/round-1/p1-local.jsonl
   python tools/iron-sparring-report.py runs/human-iron-rematch-01/trace/round-1/p1-local.jsonl --examples 3
   ```

## Teardown / reuse

- The runtime folder `runtime/hvi-iron-rematch` is self-contained and may be
  reused for further rematches as-is; only pick a fresh `--out` each time.
- To remove the online profile: close all game processes, then
  `dotnet $arena online --game-dir runtime/hvi-iron-rematch --restore`.
- Deleting the hardlinked files only drops this folder's links; the bytes in
  `runtime/yr` / `runtime/upstream` remain intact, and vice versa.
- Ownership: this document and `runtime/hvi-iron-rematch` are the only new
  artifacts; `runtime/hvi-human`, `runtime/hvi-iron`, inputs, and any live
  game were not modified.
