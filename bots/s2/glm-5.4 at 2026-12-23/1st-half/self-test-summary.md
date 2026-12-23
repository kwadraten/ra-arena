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
