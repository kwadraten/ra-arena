# polaris

RA Arena bot in C++20.  It plays Russia (`sides: [8]`) on all four ladder maps from either
spawn and uses only the referee's per-seat observation.

## Files

| file | contents |
| --- | --- |
| `main.cpp` | per-step orchestration: parse, opening, placement, production, army, harvesters, repairs |
| `world.h`, `world.cpp` | observation model, map memory, object tracking, navigation fields, order book, per-map tables |
| `eco.h` | MCV opening, building placement, production priorities, repairs |
| `mil.h` | army roles, attack waves, base defence, scouting, harvesters, engineers |
| `maps.h` | compact static tables of the four ladder maps: terrain kinds, ore, gems, trees, rocks, derricks |

## Never forfeiting

A rejected or duplicated order costs the whole match, so the bot is strict about what it sends:

- every `produce`, `place`, `attack`, `capture`, `repair`, `sell` and `deploy` order is the id of
  an action the engine offered in the same step;
- `r:` requests are used only for `march` and `attack_march`, and only to cells inside the
  playable rectangle of the map (verified with probes on all four maps) that are not under a
  building;
- `set_rally` is never used: the engine rejects it on cells that the observation does not
  identify, and one rejection forfeits the match;
- no superweapon is built or fired;
- one order per own object per step, one per production lane, one placement per step, and the
  reply stays under 16 KiB and under `maxOrdersPerStep`.

## Opening

The MCV walks to a deploy site that was verified for the map and the spawn it was given, and
deploys as soon as the engine offers the action within two cells of it.  Deploying is
irreversible (the engine offers no pack-up action), so the site table is static and every
candidate was checked to leave room for a whole base.  If every site fails the bot deploys
wherever the footprint fits.  A replacement MCV never walks back to the original site: the base
is in the way, so it deploys next to the buildings.

## Economy

- Build order on a rich map: power plant, refinery, barracks, second refinery, war factory, power
  plant, second war factory, radar, tech centre.  With a full treasury the second refinery comes
  before the war factory, because it brings a free harvester.  The second war factory is bought
  out of banked credits - more than 2500 in the bank with two refineries standing, or more than
  6000 whatever the refineries, and a third above 9000 - so it never delays a tank: one factory
  turns out a tank every forty steps, and a base that earns twice that would otherwise sit on
  its credits.  A base that is outnumbered does not starve its army of buildings, but only
  while the bank is empty: with more than 4000 credits the second dock is bought anyway, because
  a bank that cannot be spent is worth nothing.
- An ore-poor map is treated differently.  Hail-mary holds about two hundred cells of ore and
  gems for both sides, so the fight there is decided in the first ten minutes: two harvesters,
  then four tanks, then the rest of the economy; the second refinery waits until four tanks
  exist, and a second war factory is not worth its price before the first tank column has left -
  the treasury there is the whole economy, and two thousand credits spent on a factory are two
  tanks that never reach the tempo wave.  Three harvesters are the most an ore-poor map gets.
- The first refinery is placed beside the field next to the base, because a short walk is what
  pays in the first minutes.  The second one goes to the biggest field that is still inside the
  build radius: the small field beside the base runs dry long before the harvesters do.
- Six harvesters are the target, five while the enemy's army is the bigger one: a base whose
  tanks are outnumbered does not catch up by starving its harvesters.  Before the first tanks the
  count is smaller - three with a full treasury, two with a small one or on an ore-poor map, where
  the refinery's free harvester is the whole economy.  While the base is being shot at, guns come
  first: six tanks before the next harvester.  A harvester the bank cannot pay for never blocks
  the lane: the tank it can afford is built instead.
- Harvesters are left alone: the engine runs the whole mine, return, unload cycle by itself and
  every order restarts it.  A harvester is only touched when it is demonstrably stuck - its load
  has not changed for a minute, or it stands still with an empty hold.  Then it is sent to a
  harvest candidate that is believed to hold ore (map-file fields first), a candidate that
  raises nothing condemns the patch around it, and a harvester with nothing to harvest walks to
  the nearest field that still holds ore.  A full load with no refinery to sell it to is left
  where it is.

## Production

- One item per factory is kept in each lane, so no factory idles while money is available.
- Army parity decides where the money goes.  The bot compares the fighting value of its own
  army with every enemy unit it can see; while the enemy's army is the bigger one, only the
  buildings the base cannot do without may take the money a tank is waiting for, and the
  saving window below never opens.
- Buildings the base cannot do without come before any tank; every later building has to leave
  a tank's price behind.  When that leaves the next building out of reach, the unit lanes stand
  still for up to 150 steps so the credits can accumulate - never while the enemy is ahead, and
  never while the base is under attack.
- Army: heavy tanks, with flak tanks once a real aircraft has been seen, two V3 launchers and
  apocalypse tanks once the tech centre stands.
- Infantry is a small squad that stays at home: four conscripts and one shock trooper (four
  conscripts on an ore-poor map), flak troopers only against real aircraft, engineers only for
  oil derricks that have actually been seen.  The squad waits five cells from the construction
  yard, inside the range of the turrets and clear of the base's own footprints, and only engages
  what comes within eleven cells of the base; it never joins a wave.  A squad that keeps dying is
  a leak rather than a defence, so after sixteen combat infantry have been bought the lane stops
  replacing them, and shock troopers and engineers are bought twice and three times at most.
  Apart from the first minutes, when there is no tank to wait for, infantry is bought only from
  money a tank does not need.

## Army

- Units gather at a staging point seven cells from the construction yard, toward the map centre,
  which is inside the range of the turrets around the refinery and clear of our own building
  footprints.  When a stronger enemy force comes within sixteen cells of the base, the home army
  stands inside that range instead of walking out to meet it, and only engages once the enemy is
  inside it or the home army is the stronger one.
- Home units are leashed to the base: twelve cells, about as far as the turrets around the
  refinery reach, and a unit that has wandered past the leash walks back instead of fighting.
  Inside the leash a vehicle takes the shots that are within reach of its gun, but it does not
  walk out to a target that is more than nine cells from the base: twenty-five tanks were lost
  one at a time that way, seven to fourteen cells out, each marching out alone to meet a raid it
  could have waited for.  A siege launcher that bombards the base from further out is the one
  target worth a sortie.  A vehicle that is outside the leash walks back to the staging point
  even when it is already standing next to it: tanks that waited a few cells beyond the range
  of the turrets were shot one at a time by launchers that outranged the staging point.
- A wave leaves only when it can win, and it is made of vehicles only: the rifle squad stays
  behind.  What it has to beat is the enemy's army, plus what the enemy base can shoot back
  with, plus what its factories can send into the fight while the wave is on its way.  The group
  at the staging point has to be worth at least 24 points (a heavy tank is 3, a rifleman 1) -
  33 when no enemy building has ever been seen, because the turrets behind the ore field are then
  not in the count - and 1.2 times that sum, or 1.0 times it when the base is defended by
  buildings rather than by an army and after twenty minutes; or the army as a whole 1.4 times it
  with 18 points in hand.  An
  enemy with next to nothing in the way is attacked by 9 points.  In the last quarter of the game
  the margin shrinks to 0.6, and the last ten minutes send whatever there is, because a draw is
  worth half a point and a loss nothing.
- A raid does not stop a wave.  The weakest vehicles at the staging point stay behind as a guard,
  enough of them that what is at the gate meets one and a half times its own strength once the
  turrets and the rifle squad are counted, and the wave is measured without them.  When the guard
  holds the gate, the part of the enemy army that stands there is not counted against the wave
  either: it is not at home to defend its base.
- On an ore-poor map there is a tempo wave as well: five tanks at the staging point that match the
  enemy's armour plus half its infantry plus its known defences leave as soon as they exist, four
  when the enemy base has never been seen.  The part of the enemy army that stands at our own
  gate is left out of that count while the guard holds it.  The enemy's infantry screen is worth far less than its
  tanks, and a few riflemen in front of the base are the garrison's business, not a reason to hold
  the wave back.
- The wave goes for the enemy's economy and production - refinery, war factory, construction
  yard, and a charged superweapon silo first of all - rather than for the gun line in front of
  it.  When no enemy building has been seen yet it marches on the place where enemy units were
  last seen far from our own base (a base stands next to its army), else on the place the enemy's
  MCV was last seen, else on the enemy's spawn and then the biggest ore field on its side of the
  map.  A scout walks the same route and reports the base on the way.
- Reinforcements join a wave that is still alive, except the guard.  A wave that has been gutted,
  that is down to half of what it has to beat, or a base that is being overrun by more than the
  home army and the turrets can hold, turns around; no new wave leaves for 150 steps afterwards.
- A unit only takes a shot at a target within reach of its gun.  The engine offers a shot at
  every enemy anything of ours can see, and taking one from across the map sends the unit off
  on its own.  Targets that several units can reach are preferred, and a terror drone that gets
  close is shot first.

## Defence

- Two lasers go up as soon as the refinery stands, then tesla coils, then flak once an aircraft
  has been seen.  The budget grows when the base has been raided several times, but at most nine
  turrets are bought in a game and under attack only the first two lasers may take the money a
  tank is waiting for: a turret that is shot down and built again is a tank that never existed.
- Turrets are placed beside the refinery, on the side the enemy comes from, and at the near edge
  of the ore field the harvesters work: a harvester that dies on the field costs more than the
  turret that would have covered it.

## Engine quirks the bot works around

- Units under a building's footprint are missing from the observation, and when the building is
  destroyed they come back - reported as ours even when they are the enemy's.  In one game
  thirteen conscript orders turned into forty-two conscripts in our own list that way, which
  inflated the army, wasted orders and fed the wave gate.  A unit that first appears where one of
  our own buildings has just vanished is therefore marked foreign: it is never ordered and never
  counted, in the army, in production or in placement.
- A building is never placed on top of one of our own vehicles, and the places where the squad and
  the army stand are kept three cells clear of our own footprints: a unit that walks under a
  building cannot be ordered, does not shoot and does not count.
- A vehicle that is given an order in the very step it first appears stays on its build cell
  inside the war factory for the rest of the game: the engine is still walking it out, and a
  march from there is never carried out.  On hail-mary five tanks of one army were lost that
  way.  A fresh vehicle is therefore left alone for its first ten steps, and while it stands on
  the cell it was built on it is not counted in the army, does not muster for a wave and gets
  no order except one march every thirty steps to a different cell around the factory footprint
  - the only thing that ever freed such a unit.

## Known limits

- No rally points, no superweapons, no packing up the construction yard.
- Building footprints are assumed from the type (the engine validates the real ones) and are
  only used to steer placement scoring.
- The deploy sites, the playable rectangles and the ore tables are static per map; anything the
  bot observes overrides the tables.
- On ice the second spawn has sixty cells of ore beside it and the big field twenty-five cells
  away, and the engine offers almost no building room further north, so the harvesters there
  walk a long way once the first field is gone.
- Hail-mary is ore-poor and close: a game there is decided by the first tank column that
  reaches the enemy base, and the tempo wave is a bet on being the one that gets there first.
