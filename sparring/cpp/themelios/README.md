# Themelios

RA Arena C++20 migration of the former local Iron bot, not the Brood War Iron. It implements the v2 process protocol and uses the published RA Arena observation view only. `macro.hpp` and `tactics.hpp` preserve the macro/terrain/mission split.

- Adapts starting build, economy, production lanes, factory recovery and defensive investment to faction, visible threat and resources.
- Uses local combat strength, target value, focus fire, defense and offensive objectives to pick actions. Searches for remaining opponents instead of blindly repeating the last attack.
- Shares rules facts and order validation with Stardust and the new Iron; the decision policy itself is independent.

This is a behavioral port, not a frame-for-frame recreation of every old specialist. Stage the C++ version with `tools/stage-cpp-sparring.py`; see the [reproduction guide](<../../../docs/sparring-deployment.md>).
