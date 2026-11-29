# radiation-drop — Iraq DESO/HTK flank bomb

`bots/sparring/radiation-drop.lua` is a standalone single-file sparring bot for
Yuri's Revenge on **B2** (`XTN04T2.MAP`). Pick **Iraq** (country index `6` in
Arena). It builds the ordinary Soviet opening, then turns a Flak Track plus
Desolators into a flanking radiation bomb while the rest of the army presses the
front. If DESO/HTK or a legal drop never appears, it keeps playing a normal
Soviet macro/attack game; tactical rules with only starting units also work.

## Real tactic

The Flak Track (`HTK`) is a five-slot Soviet APC and is explicitly used to
deliver special infantry such as the Iraqi Desolator. The Desolator (`DESO`)
has 150 HP, can deploy to irradiate a large area, is immune to its own
radiation, and its fields stack. The field hurts both sides, kills infantry
quickly and damages light vehicles, but it does **not** damage buildings and
cannot target aircraft.

The match plan is therefore:

1. Build the Soviet economy and barracks, then a war factory and radar.
2. Produce a Flak Track and several Desolators.
3. Walk the Desolators into the track (native `board` cursor), then drive wide
   around the main fight rather than through it.
4. While the track flanks, conscripts/tanks/other Flak Tracks press the enemy
   centre or defend the base. This pins the defender and gives the drop time.
5. At a soft target ( infantry/vehicle cluster, refinery/war-factory approach,
   or a defended production chokepoint), stop, unload and deploy. Overlapping
   fields are the bomb; the track immediately leaves the field.
6. If the enemy is not giving a safe flank, keep the cargo and let ordinary
   ground pressure create one. Do not drop into our own army.

Sources:

- [Desolator (Red Alert 2)](https://cnc.fandom.com/wiki/Desolator_(Red_Alert_2)) —
  deployment, friendly fire, stacking fields, building/air limitations,
  transport/IFV use.
- [Flak Track](https://cnc.fandom.com/wiki/Flak_Track) — five infantry slots,
  speed, use as a delivery vehicle for Desolators, light armour.
- [Iraq](https://cnc.fandom.com/wiki/Iraq) — Desolator is Iraq-exclusive.
- [CnCNet forum: countering infantry without Iraq](https://forums.cncnet.org/topic/10321-how-would-you-counter-us-infantry-with-soviets-if-you-are-not-playing-iraq/) —
  community discussion of Iraq/Desolator as the Soviet infantry answer and of
  going around static positions with armour and pressure rather than feeding
  units into them.

## What the Lua does

### Macro (also the fallback)

Build order: `NAPOWR`, `NAHAND`, `NAREFN`, `NAWEAP`, `NARADR`. A second power
plant is added only if the economy reports low power. Unit caps are small so a
queue cannot reserve the whole treasury:

| type | cap | max in flight/queued |
| --- | ---: | ---: |
| `E2` Conscript | 8 | 2 |
| `HTK` Flak Track | 2 | 1 |
| `DESO` Desolator | 5 | 2 |
| `RHINO` Rhino | 6 | 1 |

One construction order is outstanding at a time; finished buildings are placed
before another is started. The MCV deploy is retried on a different cell if B2's
lower spawn refuses the foundation (the first offer can be admitted and then
fail). Repairs and harvest orders are used only when offered. If `DESO` is not
offered (wrong country, lost radar, or tactical mode), the train chooser falls
through to Rhinos/Conscripts and the bot remains a normal attacker.

### Drop state machine

- A track is reserved only when a Desolator exists or is already in production.
- Boarding uses real `api.actions("board")` offers whose actor is `DESO` and
  whose target is that track. If the enter cursor is not offered, both the
  track and the Desolators walk toward each other. The script never assumes a
  fixed passenger count.
- The track waits for stragglers for a bounded grace period, then leaves with
  whatever is aboard. An empty or dead track releases the reserve.
- Targets are scored from `api.enemies()`: infantry high, vehicles medium,
  production/refinery/radar/power buildings above ordinary buildings. A target
  close to our own ground units is rejected, and targets near our base are
  avoided. Targets away from the ground push are preferred, which produces a
  flank instead of a second frontal attack.
- Pathing is local and legal: every step picks a `move`/`attack_move` cell from
  the current action offers. A wide shoulder point is generated
  perpendicular to the track-to-target line; if progress stalls, the script
  tries the other shoulder and eventually falls back to direct approach.
- `unload` is used only from a real unload offer, within eight cells of the
  chosen target and only when no friendly unit (except the Desolators/track)
  is inside the safe radius. If the track is nearly dead, it may release early
  in a safe cell rather than lose the cargo.

### Not irradiating our own army

- A drop target within seven cells of a non-drop friendly unit is not selected.
- Unload is refused while a friendly unit is within eight cells of the track,
  or within five cells of one of our buildings.
- Deploy orders are issued only for unloaded `DESO` units near the drop cell.
- The track is ordered out of the field immediately after unloading.
- After the first deploy, a hazard zone is remembered for roughly 40 seconds.
  Ground units inside it move out before attacking, and ground target selection
  ignores enemies inside the hazard. Desolators are immune and are not moved.
- If a deployed Desolator later has friendly units within six cells but no enemy
  within eight, the script can use the deploy toggle to clear its field.

### Ground pressure

Every non-Desolator, non-harvester, non-MCV, non-drop-track unit is used.
Visible enemies are attacked through offered `attack` actions, preferring the
base threat during a defence and otherwise the nearest/valuable target. Without
an attack offer, units receive `attack_move` toward the base threat, the enemy
centre, or a forward point through `api.rally()`. This is what occupies the
enemy while the track goes wide. If the base is threatened and no safe drop
target exists, unloaded Desolators may use their direct rad cannon to defend;
that shot is not a deployment and cannot irradiate friendly units.

## Suggested match configuration

The bot does not require a special file, but this is the intended B2/Iraq
sparring setup (paths relative to the config):

```json
{
  "rules": "full",
  "map": "b2",
  "bots": {
    "radiation-drop": "bots/sparring/radiation-drop.lua",
    "pressure": "bots/pressure.lua"
  },
  "lineup": [
    { "bot": "radiation-drop", "side": 6, "waypoint": 0 },
    { "bot": "pressure", "side": 0, "waypoint": 1 }
  ],
  "unitCount": 0,
  "startingCredits": 10000,
  "intervalFrames": 16,
  "botMs": 600,
  "maxFrames": 36000
}
```

Against the built-in AI, use one bot with `"side": 6` and a different
`nativeAiSide` (for example `8`), with `rules: "full"` and `map: "b2"`.

## Constraints and honest limits

- **Iraq required.** Without Iraq the engine will not offer `DESO`; the script
  detects that by the produce list and plays the fallback. It does not fake a
  country or unit.
- **B2 is the tuning target.** The logic uses the public rally and observed
  enemies, not hard-coded spawn coordinates. On other maps it still runs, but
  the flank shoulder and timings are not tuned there.
- **Radiation is not a building-killer.** The drop is aimed at infantry,
  vehicles, miners and the approaches to production. It cannot destroy a
  construction yard by itself; ground units must convert the disruption.
- **Native cursor rules win.** `board`, `unload` and `deploy` are only issued
  when the current snapshot offers them. A transport that is moving, a
  Desolator without a legal deploy cursor, or a passenger with no route simply
  causes the script to wait or move; it never sends a guessed order.
- **No global pathfinding.** Movement follows the engine's local move cells.
  If both shoulders are blocked, the bot flips sides and eventually falls back
  to direct approach or ordinary ground pressure. It can lose the track to a
  prepared defence.
- **Order rate.** The script returns at most 12 orders per decision and uses
  the usual one-order-per-unit rule. For CnCNet, `intervalFrames` of 16 or
  more is recommended when many units are active.
- **Friendly fire is real.** The safety radii are conservative but not a formal
  proof. If the enemy pulls our ground units into the drop cell after the track
  has already stopped, the hazard-avoidance code moves them out on later
  decisions; some damage in that transition is possible.

Local references used while implementing: [Lua SDK](../..//docs/lua.md),
[pressure macro](../pressure.lua), and the native transport/action gates in
`native/arena_visibility.h` and `native/arena_production.h` (board requires the
native Enter cursor, unload requires an occupied ready own transport, deploy
requires the native deploy cursor).
