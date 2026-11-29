# Iron held-out mirror comparison (iron-latest vs iron-r8-b2)

Modest independent held-out comparison of the current packed Iron bot against the
fixed `runs/iron-r8-b2` snapshot, mirrored (Iron vs Iron variant) on two maps that
are not part of the bots' tuning history on B2. One seat-swapped pair per map, same
country (`side`) and same scenario seed within each pair.

> **Crucial limitation:** these are two bot-vs-bot mirror matches per map (4 rounds
> total). They compare two Iron versions against each other. They say **nothing**
> about winrate against human players — humans play nothing like either bot, and no
> human data was collected here.

## Bot identity (SHA-256)

| Bot | Source file | SHA-256 |
| --- | --- | --- |
| iron-latest (as tested) | `bots/iron-packed.lua` snapshotted 2026-11-29 ~12:30 | `33c02874bb20a5474c195b55080bb48904ffc8ebdb6e632195bf3a03dce2a69c` |
| iron-r8-b2 | `runs/iron-r8-b2/iron.lua` (frozen regression snapshot) | `5ba90e6d59fb0b1e383f946dbb851190346821564c3e1c0dd06144613c78b171` |

Byte-identical copies are stored next to each config as `iron-latest.lua` /
`iron-r8-b2.lua`; the match manifests under `match/manifest.json` re-record the
same digests.

**Version caveat:** the tested `33c02874…` snapshot **predates** the currently
published `bots/iron-packed.lua` (`82850d9a17aec088cbd5f47f5b2a05ef559df53b1b075d5a70a48f08d7cca89a`,
per `docs/iron-human-rematch.md` and a same-day re-hash). Iron was edited while
these matches ran, so every result below reflects the older packed build, not
the current one. Nothing here was re-run against `82850d9a…`.

## Runner

`dotnet runtime/iron-human-release/RaArena.dll` (build of 2026-11-29 12:16). Exact
commands (run from the repo root; the two official pairs were intended to run
sequentially to avoid self-inflicted CPU competition between rounds — this says
nothing about whatever other load the machine was under, which was not measured
or controlled):

```powershell
dotnet runtime/iron-human-release/RaArena.dll run --engine vera --mode headless --lua-worker aot --trace none --config runs/iron-human-holdout-ice/config.json --out runs/iron-human-holdout-ice/match
dotnet runtime/iron-human-release/RaArena.dll run --engine vera --mode headless --lua-worker aot --trace none --config runs/iron-human-holdout-xmp02t2/config.json --out runs/iron-human-holdout-xmp02t2/match
```

## Conditions

| Setting | ice pair | XMP02T2 pair |
| --- | --- | --- |
| Map | `ice` alias = retail `XMP32S8.MAP`, starts 0/6 | retail `XMP02T2.MAP`, waypoints 0/1, rally (95,104) |
| Scenario seed | 31079 (fixed, both rounds) | 175321 (fixed, both rounds) |
| Country (`side`) | 2 (both seats, both rounds) | 0 (both seats, both rounds) |
| Seat swap | round 1: latest=P1/wp0, r8-b2=P2/wp6; round 2 mirrored | round 1: latest=P1/wp0, r8-b2=P2/wp1; round 2 mirrored |
| `startingCredits` | 10,000 | 10,000 |
| `maxGameMinutes` | 60 | 60 |
| `unitCount` / superweapons | 0 / off | 0 / off |
| Timing | lockstep, ranked, `botMs` 600 | lockstep, ranked, `botMs` 600 |
| Lua worker / trace | AOT / `--trace none` | AOT / `--trace none` |
| `repeats` | 1 (runner auto-generates both seat orders) | 1 |
| `intervalFrames` | **64** (see note) | **64** (see note) |

### intervalFrames note (deviation from the usual 16)

The AOT worker enforces a hardwired whole-match Lua instruction budget
(`LuaWorker.cs` `TotalInstructionBudget = 200,000,000`) with no CLI or config
override. A first attempt at the benchmark-default `intervalFrames: 16` was
**inconclusive**: games on ice did not resolve before ~20–48 game-minutes, and in
every round whichever bot sat in P2 exhausted the budget first, producing
artifactual forfeits at frames 55,296 and 130,928 instead of real endings.
`intervalFrames` is identical for both seats, so raising it to 64 (one decision
every ~1.4 game-seconds) preserves fairness while giving enough budget headroom
for games to end on elimination or the game clock instead of the budget ceiling.
Corrected math: a full 60-minute game is 162,000 frames, so interval 16 means
10,125 callbacks and interval 64 means 2,531 callbacks per seat.

## Results — inconclusive: systematic P1-seat inertness artifact

**The comparison failed to produce a fair measurement.** Across every round of
every run, whichever bot sat in **P1 was inert** — exactly 3 orders total (two
or three scout moves in the first ~130 frames, then nothing), zero production
slots, zero buildings ever constructed, MCV never deployed — while the P2 bot
played a full game (12k–17k orders, 3–4 production slots, complete base
including `GATECH`/`GAAIRC`). The inertness follows the **seat**, not the bot:
it struck iron-latest in round 1 of the ice pair and in both diagnostics, and
iron-r8-b2 in round 2 of the ice pair.

### ice pair (official, intervalFrames 64, maxGameMinutes 60)

`runs/iron-human-holdout-ice/match/results.jsonl`:

| round | P1 | P2 | orders P1/P2 | prod slots P1/P2 | status | winner |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | iron-latest | iron-r8-b2 | **3** / 12,647 | **0** / 3 | forfeit @f67,008 | P1 (artifact) |
| 2 | iron-r8-b2 | iron-latest | **3** / 17,609 | **0** / 4 | timeout @f162,000 | none |

Round 1 ended at frame 67,008 when iron-r8-b2 (P2) hit the instruction-budget
wall — while fighting an opponent that literally never built anything. The
"win" for iron-latest is a bookkeeping artifact of `BotForfeit`: in a duel the
non-faulting seat is awarded the game regardless of game state. Round 2 ran the
full 60 minutes: iron-latest (P2, active) failed to destroy a completely inert,
never-deployed opponent before `maxFrames`. Neither round measures a difference
between the bots.

### Cadence diagnostics (not part of the comparison)

Two extra single-round probes (`--round 1`, maxGameMinutes **10**, otherwise
identical ice configs) were run in parallel to test whether the inertness was
caused by the coarser cadence. They were diagnostics only, run outside the
paired design, and are kept in `runs/iron-human-holdout-diag-i16/` and
`runs/iron-human-holdout-diag-i64/`:

| run | interval | orders P1/P2 | prod slots P1/P2 | status |
| --- | --- | --- | --- | --- |
| diag-i16 | 16 | **3** / 3,575 | **0** / 3 | timeout @f27,000 |
| diag-i64 | 64 | **3** / 2,226 | **0** / 3 | timeout @f27,000 |

Changing cadence alone did not resolve the issue. P1 also used waypoint 0 in
every probe, so seat and spawn are confounded. Both bots share MCV opening
logic; the historical ice-map edge/deploy failure in `iron-validation.md` is
another explanation. These runs cannot isolate a runner/house-index regression
from a spawn-specific movement/deployment failure. The discriminating test is
to swap the *waypoints* while keeping the seat fixed and inspect that seat's
initial deploy/move offers and accepted orders.

### XMP02T2 pair — not run

The XMP02T2 seat-swapped pair was configured (`runs/iron-human-holdout-xmp02t2/`,
config retained) but **never started** once the ice pair plus diagnostics showed
the seat artifact would invalidate it. Scope was closed before dispatching it.

### Abandoned first attempt (for the record)

An earlier ice run at `intervalFrames: 16` / `repeats: 2` / maxGameMinutes 60
was discarded after all four rounds ended in instruction-budget forfeits
(P2 faulting first each time: rounds at f55,296 and f130,928, repeated once
because fixed-seed repeats are deterministic duplicates). Its output directory
was replaced by the final `match/`; this paragraph is the surviving record.

## What can and cannot be concluded

- **Nothing** about which bot is stronger — the seat artifact removed one side
  from every game.
- **Nothing** about human winrate — see the crucial limitation above; no humans
  played, and even a clean mirror result would not transfer.
- Weak positive signal only: iron-latest (`33c02874…`) played coherent long
  games whenever seated P2 (orders, full base build-out, production) under the
  release runtime with AOT workers, as did iron-r8-b2 in the same seat. Both
  bots are *capable* of running on this runner; the harness seat handling is
  the suspect.
- Any rerun should first reproduce/explain the P1 inertness (a cheap check:
  same-bot mirror `iron-latest` vs `iron-latest`, watch whether P1 idles), and
  should snapshot the bot it actually tests.

## Fair limitations

- **No human winrate conclusion.** This is a mirror matchup of two bot versions;
  no human opponents participated. Performance differences here cannot be
  extrapolated to winrate against humans.
- **P1-seat artifact dominates everything.** Results are invalidated by the
  systematic inertness of whichever bot sat in seat P1; see Results. The bot
  comparison itself is confounded before any skill signal can exist.
- **Tested build is stale.** `iron-latest` here is `33c02874…`, which predates
  the published `82850d9a…`; conclusions (already nil) would not carry over.
- **Sample size.** Even had it been clean: one seed per map, one seat-swapped
  pair. Mirror matches have high variance; a single pair per map can at most
  flag large regressions, not measure skill difference.
- **Mirror-matchup artefact.** Both bots are Iron-lineage and share most decision
  logic, so games can degenerate into stalemates that neither side would produce
  against a different opponent. A draw or timeout here is weak evidence in either
  direction.
- **intervalFrames 64.** Decision latency (≈1.4 game-seconds per step) is coarser
  than the 16-frame benchmark cadence both bots were tuned/tested with. Symmetric
  and fair, but it changes effective micro/reactivity for both sides equally.
- **Instruction budget.** The runner's per-match Lua instruction cap
  (200M per seat) is an engine-level guard, not a game rule; in very long games
  (close to the 60-minute cap) either seat can still hit it, in which case the
  result is a forfeit artifact, not a real win. Check `faults` in
  `results.jsonl` before reading any winner column.
- **One runner build.** All rounds used the single `iron-human-release` build;
  runner-version effects are untested.
- **Execution hygiene.** The official ice pair ran sequentially. The two
  cadence diagnostics did run simultaneously with each other (they are excluded
  from the comparison, so parallelism cannot contaminate it), but nothing else
  about machine load was controlled or measured.
