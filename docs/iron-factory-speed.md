# Controlled experiment: 1 vs 2 Allied war factories in stock native YR

Does building a second Allied war factory (`GAWEAP`) actually make the exact
same tank (`MTNK` Grizzly, stock cost 700) come out faster when both factories
share the single vehicle production lane? This experiment answers it with one
reproducible headless match on the retail Yuri's Revenge 1.001 engine
(`--engine cncnet`), with everything except the factory count held constant.

## Stock rules under test

From retail `rulesmd.ini` (`ini/rulesmd.ini` in this workspace, `tools/ini-roster.py`
parses the same file):

- `[General] BuildSpeed=0.7` — minutes per 1000-cost item at full speed.
- `[General] MultipleFactory=0.8` — *"a straight discount multiplier that is
  cumulative. ie at .8 you get 1, .8, .64, .512"*. Owning two factories of the
  kind being produced predicts a build time of **0.8x** the one-factory time.
- `[MTNK] Cost=700`, `Prerequisite=GAWEAP` — unchanged.
- `[GAWEAP] Cost=2000`, `Prerequisite=PROC,GAPILE,GACNST` — unchanged.

No rule for prices, the production lane structure, or `MultipleFactory` is
modified anywhere. The only map-level override is `BuildSpeed=0.24` (a uniform
scalar on every build duration, so the 1-vs-2 ratio is unaffected) plus wide
construction-yard sight so placement always has legal cells — the same pattern
as `tests/New-SdkTechMap.ps1`.

## Experimental controls

- **Single match, before/after design.** One probe seat produces 2 consecutive
  MTNK while it owns exactly one war factory, then builds and places a second
  war factory and produces 4 more consecutive MTNK. Same engine, same map,
  same house, same seed, no cross-match variance.
- **One vehicle lane, strictly serialized.** The probe never issues the next
  tank while the vehicle lane is busy, so consecutive tanks never queue behind
  each other. Queue delay (admitted produce order -> first lane entry, i.e.
  work starting) is measured separately from build time (work starting ->
  tank appearing on the field), both in engine frames.
- **No overlap with building lane.** The second war factory is only produced
  after the first two tanks have fully appeared, so no tank's build span
  crosses the change in factory count.
- **Ample power and cash.** One `GAPOWR` (200 power) against `GAREFN -50`,
  `GAPILE -10`, `GAWEAP -25` drain; the check fails on any low-power production
  frame. 50,000 starting credits against a total spend of ~12,100.
- **No threat.** The second seat is a passive `wait` bot that never deploys;
  units are never attacked, so nothing interferes with production.
- **Isolation.** The harness provisions private per-seat copies of the runtime
  under the run directory and launches both `gamemd.exe` clients on hidden
  desktops; nothing touches the installed game or other running matches.

## Map choice

The harness default `runtime/native-duel.dat` cannot host this experiment: its
spawn regions are too rough (LandType rocks/rough in every direction) for the
3x3 construction-yard foundation, so the MCV deploy offer never appears no
matter where the MCV drives. The fixture instead uses
`tests/iron-factory-speed-base.dat`, byte-identical to the little-piece-of-dune
map copy recovered from a completed native skirmish
(`runs/iron-native-economic-policy-power/.../spawnmap.ini`, SHA-256
`47f9f309c1377930e9d4a8d5d274e916b851ae37a261de4bea2f592f2fc9d1e3`), where the
MCV deploys at frame 0. The stock `AMCV Sight=6` also cannot reveal the whole
foundation, so the fixture overrides `AMCV Sight=9` — the same value the sdk
fixtures (`tests/New-SdkYrP5cMap.ps1`) use. `unitCount` is 4 because with
`unitCount` 0 no deploy offer is exposed at all in the native engine
(observed); the starting infantry and tanks are scattered away from the deploy
area first, then ignored, and subtracted as a baseline when counting produced
tanks.

## Reproduce

```powershell
$out = "runs/iron-factory-speed-$(Get-Date -Format yyyyMMdd-HHmmss)"
powershell -NoProfile -ExecutionPolicy Bypass -File tests/Invoke-IronFactorySpeed.ps1 -Out $out
```

The wrapper stages the fixture map (`tests/New-IronFactorySpeedMap.ps1` ->
`runtime/iron-factory-speed.dat`), runs one round of probe vs idle with
`dotnet/Arena` on `--engine cncnet` in headless mode, and validates the probe
trace with `tests/check-iron-factory-speed.py`, writing
`factory-speed-report.json` into the run directory. The match is allowed to
time out after the measurement; every tank finishes long before.

## Results

<!-- RESULTS -->
Pending — filled in from `runs/iron-factory-speed-20261129-160321`.
<!-- /RESULTS -->

## Interpretation and limitations

- All durations are engine frames (game-speed 3 skirmish = 20 fps logic rate);
  ratios are frame-count ratios and frame-rate independent.
- Frames are sampled at decision points (`intervalFrames = 2`), adding up to a
  few frames of quantization at both ends of each measurement; averaging over
  4 consecutive two-factory tanks bounds the noise in the reported means.
- Queue delay is nonzero because native commands are validated and dispatched
  in batches of about 8 frames; it is reported separately and excluded from
  build time.
- The second tank measured under one factory is less precise than a longer
  series would be; the design trades precision for wall time. `BuildSpeed`
  acceleration is linear in cost, so the ratio is unaffected.
