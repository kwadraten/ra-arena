# self-test-summary — sentinel

All runs are non-ranked development self-tests (`--allow-unsandboxed-cpp`,
`cppMode: development`). Opponent is the built-in `native-easy` / `native-medium`
sparring AI, which has a 1.25x mining-income advantage; the ranked evaluation is
bot-vs-bot, so native-AI results are a lower bound on relative strength.

## Forfeit / protocol robustness (primary metric)

- **0 `invalid_action` forfeits** across every tested configuration.
- Verified over the full randomized parameter space on all four official
  retail maps (`XMP32S8` ice, `XHailMary`, `TourOfEgypt`, `PcOfDune` dune)
  crossed with `unitCount ∈ {0,10}`, `startingCredits ∈ {5000,20000}` and
  `superweapons ∈ {false,true}` — 16 configurations, all completed legitimately
  (win / loss / timeout draw), `faults: null` in every `results.jsonl`.
- Additional coverage on custom `.yrm` maps (ore, no-ore plot, jungle, snow,
  urban, naval) vs `native-medium`/`native-brutal`: 0 forfeits.

## Economy / build-order verification

- Build chain confirmed working: conyard → power → barracks → refinery →
  war factory → harvesters → tanks on ore maps.
- No-ore maps correctly produce 0 harvesters and spend the fixed budget on army.
- Building over-production eliminated: hard caps (verified max ~3 refineries,
  ~2 war factories, ~2 power plants vs. the earlier 9-refinery spam).
- `unitCount:10` MCV deploy bug fixed (deploy candidate now matched to the MCV
  unit id; MCV excluded from combat/scout movement that cancelled deploy).
- Harvester unload loop fixed: harvesters in harvest mode are left to the
  engine harvest AI; cargo-carrying stragglers route back to the refinery.
  Verified credits now grow on low-credit (`5000`) starts where they previously
  pinned at ~0.

## Wins observed

- `YiKuaiDi.yrm` (no-ore plot, `unitCount:0`, `startingCredits:10000`,
  `native-easy`): **WIN** at decision 173 — aggressive attack focus destroyed
  the enemy base under `shortGame` rules.
- `YiKuaiDiOre.yrm` (ore plot, `native-easy`): timeout draw.

## Known limitations

- vs `native-easy`/`native-medium`/`native-brutal` the bot wins some games,
  draws or loses the rest — expected given the built-in AIs' 1.25x income edge
  and superior micro. No crashes, no forfeits, games always run to a
  legitimate conclusion.
- `unitCount:10` games show a ~600-step delay before the MCV deploy candidate
  is offered by the engine; the bot waits and deploys correctly once offered.

## Reproduce

```
python3 tools/build-cpp-bot.py --bot bots/sentinel --out <newdir>
./bin/arena/RaArena run --engine vera --mode headless --timing lockstep \
  --vera-host bin/ra-arena-vera --config <cfg>.json --game <gamedir> \
  --out <newdir> --allow-unsandboxed-cpp --trace own --trace-bot contestant
```
