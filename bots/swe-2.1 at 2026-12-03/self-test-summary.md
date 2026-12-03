# Self-test summary

Local Linux functional tests used `tools/build-cpp-bot.py` and VERA20K sparring matches against the four ladder opponents. Iterative traces verified:

- successful MCV relocation/deployment and base construction on ice, hail-mary, egypt, and dune;
- power, refinery, barracks, war factory, additional refinery/power production and placement;
- ore harvesting, infantry/vehicle production, scouting, combat orders, neutral-structure capture, and no protocol crashes in the final build configuration;
- ice specifically reached multiple refineries and Rhino production in repeated tests.

Final smoke coverage was run locally with reduced one-round configurations for all four ladder maps. Performance-sensitive behavior should still be re-verified on the official Windows x64 runner as required by the competition.
