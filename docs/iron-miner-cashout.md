# Iron manual cash-out: partial-load harvester deposits

Date: 2026-11-29. Scope: conservative manual cash-out for Iron — ordering a
partially loaded harvester into its own refinery when the treasury stalls —
verified legal in original YR 1.001 and VERA, gated behind backward-compatible
protocol negotiation.

## Problem evidence

`runs/yr-brutal-vs-iron-dune-01/trace/round-1/p1-iron.jsonl` (1690 steps,
frame 34720, chrono miners CMIN dominant):

- 933 observed low-cash frames (< 1000 credits); credits as low as 37 with a
  GAREFN at 79% and a CMIN at 57% in flight (frame 12007).
- Income events are small and irregular — e.g. 419–524 credit unloads, with
  top gaps of 2495 / 1300 / 1153 / 1134 frames between deposits.
- In the low-cash window 11019–13099, miners u10/u23/u27/u47 spent 26–67 of
  ~102 sample points stationary on ore while the treasury sat at 37 credits.
  They were mid-fill: nobody ordered them home because the stock automatic
  return only triggers on a full hull.

## Legality chain (verified in vendored sources, read-only)

1. **Original YR**: `UnitClass::What_Action_OnObject` (0x00740122..) asks the
   building CAN_LOAD for a harvester clicking a refinery; the refinery's
   CAN_LOAD DockUnload arm (0x0043C64F) answers ROGER for any
   `DockUnload=yes` building and `Harvester=yes` unit — **no cargo-full
   requirement** (`third_party/vera20k/src/sim/radio/receive.rs`). The unload
   mission pays whatever cargo is aboard and returns the miner to Harvest
   (`third_party/vera20k/src/sim/miner/refinery_dock.rs`). Chrono miners warp
   onto the pad through the same Enter path — the order doubles as the chrono
   escape for free.
2. **VERA host**: `enter` was already legal end-to-end — capability
   `actor_supports` unconditional, `View::offers` covers parameterized orders,
   `target_command` validates through `entry_click_action_with(...,
   EntryBaseAction::Select) == Enter` (`engines/vera/host/src/actions.rs`).
3. **Native YR bridge**: the `enter` gate previously admitted only
   UnitRepair/Bunker/InfantryAbsorb/aircraft docks. Extended in
   `native/arena_extended.h`: `DockUnload` building + `Harvester` unit +
   powered online + free link + stock Enter cursor admits the click, issued
   through `ObjectClickedAction` exactly like the original UI path. An
   occupied or offline pad refuses exactly as the original does.
4. **Order pipeline**: `api.order("enter", unitId, buildingId)` request
   tokens already worked (`LuaWorker.cs`, `NativeView.ResolveRequest`); no
   `a`-row offers needed or wanted.

## Cargo visibility (new negotiated view field)

Guessing load from dwell time is the conservative fallback, but both engines
can report the exact public pip information the stock sidebar shows:

- VERA host: `o` rows gain `\tcargo\t<n>` (bale count) — emitted **only**
  when the match config sets `harvestCargo: true`, which the controller
  writes only after the host advertises `harvest-cargo` in `--version`.
- Native bridge: `o` rows gain `\tcargo\t<n>` (Storage volume units) — emitted
  **only** when the seat directory contains `arena-cargo.flag`, written by
  the controller in `Assets.ProvisionSeats`. Empty hulls omit the field;
  VERA reports 0.
- Controller: parses the trailing column in `NativeView`, exposes integer
  `cargo` on Lua unit rows. Lua must tolerate absence (old pairings).

### Backward negotiation matrix (the incident fix)

Two trials (`runs/iron-strategy-dune-v1/match`, `iron-strategy-plot-v1/match`)
failed `Unknown friendly object category or type` because the first bridge
build emitted cargo **unconditionally** while the staged controllers predated
the column and treat unknown trailing fields as protocol errors. The emission
is now opt-in on both engines:

| controller \ bridge/host | old | new |
|---|---|---|
| old (no flag writer, no harvestCargo) | identical rows | identical rows — no cargo emitted |
| new (`runtime/controller-cargo`) | rows parse; cargo absent, Lua falls back to dwell heuristics | rows parse; cargo present |

In-flight games are unaffected regardless: seat directories hold their own
snapshot copies of both controller and bridge.

**Rerun commands** (updated controller + matching bridge):

```powershell
dotnet runtime/controller-cargo/RaArena.dll run --engine cncnet \
  --map runtime/little-piece-of-dune.map --mode headless \
  --config runs/iron-strategy-dune-v1/config.json \
  --out runs/iron-strategy-dune-v1/match2 --round 1 --lua-worker aot --trace own
```

`--bridge` defaults to `runtime/native/ArenaBridge.dll` (rebuilt,
backward-compatible). VERA matches need no extra flags: the rebuilt host at
`target/release/ra-arena-vera.exe` advertises `harvest-cargo` and the new
controller negotiates it automatically. The older
`runtime/iron-human-release` controller keeps working unchanged against the
new bridge — it never writes the flag, so it never sees the column.

## Bot policy (`bots/iron/tac/miner_cashout.lua`)

All gates must pass before the single lowest-priority-above-harvest bid
(priority 26, under every combat/rescue/production control):

- **strapped**: credits < 100 with any unfinished production row, or
  credits < 600 with a non-miner product in flight;
- **observed harvesting**: integer `cargo` present and ≥ 2, or the miner has
  dwelled continuously on remembered ore cells ≥ 240 frames (dwell survives
  shuffling between adjacent chunks; leaving ore resets it);
- **not returning empty**: not within the pad radius of any own refinery, and
  no order of ours younger than 200 frames;
- **no depot conflict**: at most one active run fleet-wide, latched per miner
  for 560 frames; latch clears on observed income or expiry;
- **no oscillation**: the harvest-keeper in `main.lua` skips latched miners —
  re-issuing harvest mid-enter would reset the return mission. Nothing here
  ever re-issues harvest; an aborted run falls back to the ordinary
  idle-harvest keeper naturally.

## Verification

- `tools/mock-scenarios/iron-miner-cashout.json` — mock regression: triggers
  exactly once on a strapped dwelling miner, latches, never fires beside the
  pad or with a rich treasury, re-arms after re-dwelling. Full mock suite
  passes (`iron-siteguard-escort` fails identically without this change —
  pre-existing, unrelated).
- `dotnet self-test` — cargo parser round-trip, malformed tail rejection,
  pre-v4 snapshot rejection, VERA/native row parity.
- `engines/vera/host/tests/retail.rs::extended::manual_cash_out_pays_partial_cargo`
  — native controlled fixture on retail rules: spawns power + refinery + war
  miner by an ore patch, harvests a partial hull, asserts the manual enter
  click is offered and validates, asserts the `cargo` column on the own row,
  executes the order, and asserts the deposit lands while the hull is far
  below capacity — proving the early payment, not just the order.

## Explicitly not done

- No edits to `third_party`, the packed bot, macro/squad/packer.
- No full competitive games (parent owns those).
- No additional chrono-escape logic — core behavior, covered by the same order.
