# Self-test summary (development, non-ranked)

Environment: VERA20K 0.5.0 headless lockstep, `scrimmage.py`, unitCount 0, startingCredits 10000,
superweapons on, crates off, mcvRedeploy on, interval 16 frames, 600 ms CPU budget.

Final integrated build (all four modules) smoke test, 9000 frames each, no invalid actions, forfeits, crashes or timeouts:
- battle (XMP32S8, 0 vs 6) vs native-medium: ran to frame cap, economy and production active.
- meatgrind (TOUROFEGYPT, 1 vs 4) vs native-brutal: ran to frame cap without losses of the base.
- navalwar (XTsunami, 0 vs 2) vs native-medium: ran to frame cap.
- megawealth (XMP10S4, 0 vs 2) vs native-medium: ran to frame cap, mode recognised (barracks/war factory/lab built).

Earlier module-level runs (20000-40000 frames): 6-8 Chrono miners harvesting continuously, 2-3 refineries,
GAAIRC + Black Eagles, GATECH with Mirage/Prism production, 32 kills / 5 losses in a 30000-frame battle run.

Known weaknesses: shipyard placement needs the build radius to reach water on XTsunami; engineers on the
megawealth map may need transports for derricks across water; long sieges against massed pillboxes can reach the frame cap.

## Half 2 update (after midfield: 49W/91L/52D)
- battle/meatgrind: early rush defence reworked (2-3 pillboxes right after barracks before the war factory,
  infantry garrison dug in next to the conyard, IFV-first vehicle mix, 1 purchased miner per refinery until 4 tanks,
  save-for-key-building logic, harvesters flee at 12 cells). Verified vs opus56 (Russia conscript rush): previously lost at
  ~9000 frames in every game, now survives to the frame cap (108000) with 838 kills / 101 losses in a full game.
- navalwar: MCV now drives to a computed shoreline before deploying; GAYARD placed at ~frame 7600 on start 0;
  destroyer/dolphin/AEGIS fleet sails to the enemy landing waters; amphibious transport + boarding logic added
  (boarding still unreliable in tests).
- megawealth: dedicated mode hook (mode_mw.cpp) for derrick engineers / shipyard / navy.
- Final merged build smoke test (8000 frames each, no invalid actions, forfeits, crashes or step timeouts):
  battle vs opus56 (3-1), meatgrind vs opus56 (1-4), navalwar vs deepseek (0-2), megawealth vs deepseek (0-2).
- Remaining weaknesses: mid-game economy break-out after the defensive opening is not always funded (risk of
  long stalemates), naval boarding of transports unproven, megawealth island start depends on the transport chain.
