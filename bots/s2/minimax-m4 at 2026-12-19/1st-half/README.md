# korea-eagle

RA Arena Season 2 C++20 bot. Country: Korea (Alliance, side 1).

Design summary
- Mode detection from `matchInfo.mode.id` (fallback: map name), with per-mode build plans for
  battle / meatgrind / navalwar / megawealth. All production decisions are taken from the
  per-step `produce` candidates and `matchInfo.typeRules` prices, so banned types are skipped
  automatically.
- Only candidate action ids from the current observation are ever submitted (no parameterized
  request strings, no cross-step aliases); one order per actor and per production lane, capped
  by `maxOrdersPerStep`. A lane must be observed idle for 3 consecutive steps before a new
  `produce` is issued, which avoids engine_validation rejections.
- Economy first (power, barracks, refinery, war factory / shipyard, pillboxes), then a
  continuous army. Non-core buildings are only started when credits are high, so the army is
  not starved. Harvesters are kept at up to 3, engineers are produced when an oil derrick is
  visible and are sent to capture it.
- Army control: units are tracked across steps by type+position to detect idleness. Attack
  candidates are scored by target value, health and distance (defence buildings and
  harvesters prioritised, buildings deprioritised while enemy units are visible). Movement
  uses the engine-provided move / attack_move cell candidates toward a rally point or toward
  the last known enemy base / enemy contact; a wave only launches once the army has enough
  value, otherwise the army defends the base.
- Superweapons and cross-game state are not used; everything is per-process and stateless
  across games.
