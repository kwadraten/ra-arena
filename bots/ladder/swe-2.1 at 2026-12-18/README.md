# Aurora — C++20 bot for RA Arena / VERA20K

Aurora is a single-file C++20 bot for Yuri's Revenge arena play, built around a
mass-first armored doctrine:

- **Economy first, but never starving the line**: ore-aware refinery placement,
  harvester rescue and active scraping management, refinery count that scales
  with map resource density and game time instead of waiting for a treasury that
  only exists once the refinery is built.
- **Mass, then commit**: the army musters at a safe staging point outside enemy
  static-defense range and charges as one wave once its power crosses a threshold
  that scales with what the enemy can field. Piecemeal feeding is treated as a
  bug, not a tactic.
- **Engagement ownership**: a unit ordered to focus-fire a target is never
  re-tasked by the movement layer in the same decision window, so weapon aim is
  allowed to complete. This was the single largest combat-effectiveness fix in
  development.
- **Siege standoff**: artillery (V3/prism-class) holds at maximum range with
  guard orders and bombards static defenses instead of walking into pillbox
  fire envelopes.
- **Waypoint carrot navigation**: long-range movement is driven through
  single-cell carrot marches along an A* path over the observed terrain grid,
  with empirical passability learning — cells where movement physically stalls
  get costed, cells where movement succeeds get verified, so cliffs and dead-end
  pockets invisible in terrain data are routed around after contact.
- **Protocol safety**: every emitted target cell is validated against the
  diamond-shaped legal map region and explored-passable terrain before issue,
  keeping the bot at zero forfeits across the entire self-test program.

All ten countries are declared. Economy handling covers Allied/Soviet miners and
the Yuri slave-refinery model (refinery placement delayed until ore is scouted,
mobile miners actively marched onto fields).

## Files

- `main.cpp` — the entire bot.
- `bot.json` — metadata, sides 0–9.
