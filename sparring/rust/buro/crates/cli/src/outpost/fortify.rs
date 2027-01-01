//! Home-facing ground fortifications and the electric-assault crew that
//! keeps powered defenses charged. Only legal current offers are used.
use super::*;
use crate::{
    combat::Activity,
    fronts::{Assignment, Role as FrontRole},
    params::P,
};
mod assault;
pub(crate) use assault::{Assault, exposure};
mod pickets;
pub(crate) use pickets::Pickets;

fn enemy_goal(t: &Turn) -> Cell {
    t.intel
        .directive
        .operation
        .goal
        .or(t.intel.directive.objective)
        .or(t.map.atlas.opposite)
        .or(Some(t.w.rally))
        .unwrap_or(t.w.home)
}

fn anchor(t: &Turn) -> Cell {
    let mut pts: Vec<Cell> =
        t.w.bases
            .iter()
            .filter(|b| {
                matches!(
                    t.book.kind(b.code),
                    Kind::ConYard | Kind::Factory | Kind::Refinery
                ) && b.pos.d(t.w.home) <= 25 * 25
            })
            .map(|b| b.pos)
            .collect();
    if pts.is_empty() {
        return t.w.home;
    }
    pts.sort_unstable();
    let p = pts[pts.len() / 2];
    Cell((p.0 * 2 + t.w.home.0) / 3, (p.1 * 2 + t.w.home.1) / 3)
}

/// A house that shoots through a crew of three or more.
fn bunker(t: &Turn, code: &str) -> bool {
    let s = t.book.get(code, "building", 0, None);
    t.policy.knobs.on("rush-bunkers") && s.can_occupy && s.occupy_fire && s.capacity >= 3
}

pub(crate) fn emplacement(t: &Turn, code: &str) -> bool {
    ground_gun(t, code) || bunker(t, code)
}

pub(crate) fn ground_gun(t: &Turn, code: &str) -> bool {
    let s = t.book.get(code, "building", 0, None);
    t.book.facts(code).is_defense
        && s.cost_known
        && s.price > 0
        && s.primary.base > 0
        && s.primary.range > 0
        && s.primary.reload > 0
        && crate::valuation::range_cells(s, false) > 0
}

/// Lower placement cost is better. Place ground defenses on the enemy-facing
/// arc around the core, with cheap guns in front and powered guns slightly back.
/// Battle bunkers (`can_occupy` / `bunker`) are pushed out to the chokepoint edge
/// away from the base.
pub(crate) fn bias(t: &Turn, _m: &Investment, code: &str, at: Cell) -> i32 {
    let s = t.book.get(code, "building", 0, None);
    let is_bunker = s.can_occupy || s.bunker;
    if !ground_gun(t, code) && !is_bunker {
        return 0;
    }
    let anchor = anchor(t);
    let enemy = enemy_goal(t);
    let center = Cell(at.0 + s.footprint.0 / 2, at.1 + s.footprint.1 / 2);
    let (dx, dy) = (enemy.0 - anchor.0, enemy.1 - anchor.1);
    let len = ((dx * dx + dy * dy) as f64).sqrt().max(1.0);
    let (cx, cy) = (center.0 - anchor.0, center.1 - anchor.1);
    let proj = ((cx * dx + cy * dy) as f64 / len).round() as i32;
    let perp = ((cx * dy - cy * dx).abs() as f64 / len).round() as i32;
    let dist = ((cx * cx + cy * cy) as f64).sqrt();
    if is_bunker && !(battery(t) && bunker(t, code)) {
        let choke_dist = 18.0;
        let target = Cell(
            anchor.0 + ((dx as f64 / len) * choke_dist).round() as i32,
            anchor.1 + ((dy as f64 / len) * choke_dist).round() as i32,
        );
        let mut score = center.d(target).isqrt() * 90 + perp * 12 - proj * 25;
        if center.d(t.w.home) <= 49 {
            score += 2500;
        }
        return score.clamp(-3200, 3200);
    }
    let forward = t.w.home.d(center) <= 28 * 28;
    if !forward {
        return 0;
    }
    let weighted = if t.book.facts(code).is_powered_defense {
        proj * 10
    } else {
        proj * 18
    };
    let mut score = -weighted + perp * 8 + ((dist - 10.0).abs().round() as i32) * 7;
    let ranges =
        t.w.bases
            .iter()
            .filter(|b| t.book.facts(b.code).is_defense)
            .map(|b| center.d(b.pos).isqrt());
    let nearest = ranges.clone().min();
    if battery(t) {
        return seat(center, post(anchor, approach(t).unwrap_or(enemy)));
    }
    if let Some(nearest) = nearest
        && nearest < 5
    {
        score += (5 - nearest) * 30;
    }
    score.clamp(-3200, 1800)
}

/// Whether an infantry rush calls for a cluster of guns right now.
pub(crate) fn battery(t: &Turn) -> bool {
    t.policy.knobs.on("rush-sentries") && crate::campaign::rushing(t)
}

/// Where a rush comes from: the known base of the rival or its likeliest seat.
fn approach(t: &Turn) -> Option<Cell> {
    let rival = t.intel.knowledge.primary();
    rival.and_then(|p| p.capital).or(t.map.atlas.opposite)
}

/// A battery stands six cells ahead of the core. Fresh soldiers reach it at
/// once, and no structure is left in front of it for long.
fn post(core: Cell, foe: Cell) -> Cell {
    let (dx, dy) = (foe.0 - core.0, foe.1 - core.1);
    let len = core.d(foe).isqrt().max(1);
    Cell(core.0 + dx * 6 / len, core.1 + dy * 6 / len)
}

/// All guns crowd around the same post, wherever the first one ended up.
pub(crate) fn seat(at: Cell, post: Cell) -> i32 {
    (at.d(post).isqrt() * 260 - 1200).min(1800)
}

/// Bunkers and guns take turns, bunkers first. A crew of five triples its
/// firepower inside and lives longer, but an empty bunker does nothing.
fn housed(houses: usize, all: usize) -> bool {
    houses * 2 <= all
}

/// One gun holds eight basic soldiers at bay, up to a battery of six.
fn rush_target(rush: bool, usual: usize, seen: usize) -> usize {
    if !rush || usual == 0 {
        return usual;
    }
    usual
        .max((1 + seen / 8).min(6))
        .max(if seen >= pickets::CROWD { 3 } else { 0 })
}

/// Riflemen this close to the core strike within moments.
const GATE: (i32, usize) = (24, 16);

fn rifle(t: &Turn, e: &crate::strategic::Target) -> bool {
    e.enemy
        && e.danger > 0
        && e.object.hp != Some(0)
        && !e.stats.air
        && !e.stats.building
        && crate::knowledge::BASIC_INFANTRY_CODES.contains(&e.object.code)
        && e.center().d(t.w.home) <= GATE.0 * GATE.0
        && t.intel.directive.operation.connected(t.w.home, e.center())
}

/// Whether a crowd gathers in front of the base. Thirty conscripts once stood
/// there for two thousand frames, and grew to sixty. The purse held enough for
/// four more towers. It went to a radar, two commandos and a second refinery,
/// and three towers were not enough.
fn gate(t: &Turn, near: usize) -> bool {
    t.policy.knobs.on("rush-wall") && near >= GATE.1
}

/// Guns that a tank cannot simply drive past, in the order they are put up.
const RAMPART: [&str; 4] = ["ATESLA", "GTGCAN", "TESLA", "YAPSYT"];

/// Workers that pay for a gun without taking the money of the tanks. Two of
/// them once bought a prism tower and a cannon instead of the first factory.
const PAYERS: usize = 4;

/// One gun for every body that has come so far. They stand where the next one
/// arrives, while the tanks may be anywhere.
fn stronghold(raids: u32, factories: usize, workers: usize) -> usize {
    if factories == 0 || workers < PAYERS {
        0
    } else {
        (raids as usize).min(RAMPART.len())
    }
}

/// Whether this is one of the guns that repeated attacks call for.
pub(crate) fn rampart(t: &Turn, m: &Investment, code: &str) -> bool {
    t.policy.knobs.on("bulwark") && m.raids.count > 0 && RAMPART.contains(&code)
}

/// The next gun of the stronghold, or the plant that feeds it.
fn bulwark(t: &Turn, m: &Investment) -> Option<(u8, String)> {
    if !t.policy.knobs.on("bulwark") || battery(t) {
        return None;
    }
    let near = |code: &str| {
        t.w.bases
            .iter()
            .filter(|b| b.code == code && b.pos.d(t.w.home) <= 28 * 28)
            .count()
    };
    let queued = |code: &str| {
        list(t.w.view, "production")
            .iter()
            .any(|q| text(q, "type") == code)
    };
    let factories = t.w.count_codes(t.book.codes_of_kind(Kind::Factory));
    if RAMPART.iter().map(|c| near(c)).sum::<usize>()
        >= stronghold(m.raids.count, factories, m.active)
        || RAMPART.iter().any(|c| queued(c))
    {
        return None;
    }
    let offered = |code: &str| {
        t.w.offers
            .iter()
            .any(|a| a["kind"] == "produce" && text(a, "type") == code)
    };
    let (code, stats) = RAMPART
        .iter()
        .filter(|c| offered(c))
        .map(|c| (*c, t.book.get(c, "building", 0, None)))
        .filter(|(_, s)| s.cost_known && t.w.cash.unwrap_or(0) >= s.price / 2)
        .min_by_key(|(c, _)| near(c))?;
    if t.w.surplus.is_none_or(|v| v + stats.power >= 0) {
        return Some((236, code.to_owned()));
    }
    let plant = t
        .book
        .codes_of_kind(Kind::Power)
        .iter()
        .find(|c| offered(c) && !queued(c))?;
    Some((236, (*plant).to_owned()))
}

/// Request cheap ground defenses and then electric-assault infantry once a
/// powered defense stands. Returns priorities and catalog codes only.
pub(crate) fn requests(t: &Turn, m: &Investment, tasks: &Activity) -> Vec<(u8, String)> {
    let w = t.w;
    let knobs = &t.policy.knobs;
    let mut out = Vec::new();
    if !knobs.on("economy") || !knobs.on("specials") || t.intel.directive.trade.active() {
        return out;
    }
    out.extend(bulwark(t, m));
    if let Some(code) = m.landing_gun()
        && !(list(w.view, "production").iter()).any(|q| text(q, "type") == code)
    {
        out.push((240, code.to_owned()));
    }
    let guard = tasks.assessment.pickets(t);
    let rush = guard.rush;
    let frame = if rush {
        0
    } else {
        knobs.get(P::EconomyFortifyFrame).max(0) as u32
    };
    // Guns at home delay the wave that is meant to end the game.
    let foot = w.count(crate::knowledge::BASIC_INFANTRY_CODES);
    let target = if !rush && foot < tasks.gathering(t) {
        0
    } else {
        guard.target
    };
    let cash = w.cash.unwrap_or(0);
    let built_refs = w.count_codes(t.book.codes_of_kind(Kind::Refinery));
    let built_facts = w.count_codes(t.book.codes_of_kind(Kind::Factory));
    // A local emergency outside a rush may still use the first available
    // crew. Keep this choice under the same checks as the battery.
    let emergency_house = !rush
        && m.imminent
        && cash >= 600
        && guard.houses_missing()
        && bunker(t, "NABNKR")
        && pickets::crew(t, tasks)
        && w.offers
            .iter()
            .any(|o| o["kind"] == "produce" && o["type"] == "NABNKR");
    if emergency_house {
        out.push((226, "NABNKR".to_owned()));
    } else if w.frame >= frame
        && guard.ready < target
        // Allow one replacement on the threatened flank. Never count
        // silence as permission to keep building indefinitely.
        && guard.posts < target + usize::from(guard.alert() && target<6)
        && (rush && built_refs > 0
            || cash >= knobs.get(P::EconomyFortifyCash)
                && ((built_refs >= 2 && built_facts >= 2) || cash >= 3000))
    {
        let mut best: Option<(i32, String)> = None;
        for o in &w.offers {
            if o["kind"] != "produce" {
                continue;
            }
            let code = text(o, "type");
            let cat = text(o, "category");
            let stats = t.book.get(code, cat, 0, None);
            let house = rush && bunker(t, code);
            if !house && (!t.book.facts(code).is_defense || !ground_gun(t, code))
                || !stats.cost_known
                || stats.price <= 0
                || list(w.view, "production")
                    .iter()
                    .any(|q| text(q, "type") == code)
            {
                continue;
            }
            let owned = w.bases.iter().filter(|b| b.code == code).count();
            if !rush && owned > 1 && w.count_codes(t.book.codes_of_kind(Kind::Defense)) >= target {
                continue;
            }
            let novelty = i32::from(!guard.alert() && owned == 0) * 60;
            let score = if house {
                if guard.house(t, tasks, stats.price) {
                    10_000
                } else {
                    continue;
                }
            } else {
                let immediate = i32::from(guard.urgent(t, code)) * 100;
                crate::knowledge::fortify_priority(code) + novelty + immediate - stats.price / 300
            };
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, code.to_owned()));
            }
        }
        if let Some((_, code)) = best
            && (guard.ready < 2
                || guard.urgent(t, &code)
                || !crate::economy::specialist::waits(t, 500))
        {
            let danger = w.frame >= frame + 2400;
            out.push((
                if guard.urgent(t, &code) {
                    242
                } else if rush {
                    236
                } else if danger {
                    221
                } else {
                    214
                },
                code,
            ));
        }
    }
    let crew_target = crew_limit(t, coils(t).len());
    if crew_target > 0 && cash >= 300 {
        let crew: Vec<&str> = t
            .book
            .codes_where(|facts| !facts.is_building && facts.electric_assault)
            .into_iter()
            .collect();
        let owned = w.count(&crew);
        if owned < crew_target {
            for o in &w.offers {
                if o["kind"] != "produce" {
                    continue;
                }
                let code = text(o, "type");
                let cat = text(o, "category");
                if crew.contains(&code)
                    && t.book.get(code, cat, 0, None).cost_known
                    && !list(w.view, "production")
                        .iter()
                        .any(|q| text(q, "type") == code)
                {
                    out.push((
                        if w.frame >= frame + 2400 { 219 } else { 213 },
                        code.to_owned(),
                    ));
                    break;
                }
            }
        }
    }
    out
}

fn adjacent_cells(t: &Turn, at: Cell, shape: (i32, i32)) -> Vec<Cell> {
    let mut out = Vec::new();
    for (dx, dy) in [
        (-1, 0),
        (0, -1),
        (1, 0),
        (0, 1),
        (-1, -1),
        (1, -1),
        (-1, 1),
        (1, 1),
    ] {
        for i in 0..shape.0.clamp(1, 8) {
            for j in 0..shape.1.clamp(1, 8) {
                let p = Cell(at.0 + i + dx, at.1 + j + dy);
                if p.d(at) > 1 || !t.map.walk(p) || !t.map.atlas.inside(p) {
                    continue;
                }
                if t.w.bases.iter().any(|b| {
                    let (x, y) = t.book.profile(*b).footprint;
                    (0..x.clamp(1, 8)).contains(&(p.0 - b.pos.0))
                        && (0..y.clamp(1, 8)).contains(&(p.1 - b.pos.1))
                }) || t.w.units.iter().any(|u| u.pos == p)
                {
                    continue;
                }
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// One roster for the current offers and the later movement pass. The
/// only persistent evidence of a charge is the unit's observed target.
#[derive(Default)]
pub(crate) struct Crew<'a> {
    posts: Vec<Post<'a>>,
}

struct Post<'a> {
    actor: Actor,
    goal: Cell,
    linked: bool,
    offer: Option<&'a serde_json::Value>,
}

fn coils<'a>(t: &Turn<'_, 'a>) -> Vec<Object<'a>> {
    t.w.bases
        .iter()
        .copied()
        .filter(|b| {
            b.hp.unwrap_or(100) >= 40 && crate::knowledge::charged_defense(t.book, b.code) && {
                let gun = t.book.profile(*b).primary;
                gun.ground && gun.base > 0
            }
        })
        .take(16)
        .collect()
}

// With power, one trooper boosts a coil. Two can restore a powerless
// coil, three boost it.
fn per_coil(t: &Turn) -> usize {
    if t.w.surplus.is_some_and(|power| power >= 0) {
        1
    } else {
        3
    }
}

fn crew_limit(t: &Turn, n: usize) -> usize {
    (t.policy.knobs.get(P::EconomyTeslaCrew).max(0) as usize).min(n * per_coil(t))
}

fn available(t: &Turn, a: &Activity, id: Actor) -> bool {
    a.free_for_front(id)
        && !a.riders.contains_key(&id)
        && !t.intel.directive.trade.force.contains(&id)
}

impl<'a> Crew<'a> {
    pub(crate) fn select(t: &Turn<'_, 'a>, a: &Activity) -> Self {
        let mut crew = Self::default();
        let towers = coils(t);
        let limit = crew_limit(t, towers.len());
        if limit == 0 {
            return crew;
        }
        let clearance = t.policy.knobs.get(P::SpecialChargeClearance).max(0);
        let mut pairs = Vec::new();
        for (&actor, &u) in &t.ids.units {
            if u.hp == Some(0)
                || !t.book.facts(u.code).electric_assault
                || !available(t, a, actor)
                || t.intel.targets.iter().any(|e| {
                    e.enemy && !e.stats.building && u.pos.d(e.center()) <= clearance * clearance
                })
            {
                continue;
            }
            let s = t.book.profile(u);
            let Some(range) = s.charge_range() else {
                continue;
            };
            let reach = range.div_euclid(SCALE).max(1);
            for (index, b) in towers.iter().enumerate() {
                let d = u.pos.d(b.pos);
                // Cover routes end within two cells of their chosen post.
                // Inside that margin a current object order can close the gap.
                let near = d <= (reach + 2).pow(2);
                let linked = near && u.pursues(b.id);
                let offer = if near && !linked {
                    t.w.actions(u).find(|action| {
                        matches!(text(action, "kind"), "force_attack" | "force_attack_target")
                            && !b.id.is_empty()
                            && text(action, "target") == b.id
                    })
                } else {
                    None
                };
                let key = (!linked, offer.is_none(), d, actor, b.pos);
                pairs.push((key, index, u, linked || d <= reach * reach, offer));
            }
        }
        pairs.sort_unstable_by_key(|x| x.0);
        let mut load = vec![0usize; towers.len()];
        let mut spaces = vec![None; towers.len()];
        for ((unlinked, _, _, actor, _), index, u, hold, offer) in pairs {
            if crew.posts.len() >= limit {
                break;
            }
            if load[index] >= per_coil(t) || crew.posts.iter().any(|post| post.actor == actor) {
                continue;
            }
            let coil = towers[index];
            let goal = if hold {
                u.pos
            } else {
                if !u.can("march") {
                    continue;
                }
                let spots = spaces[index].get_or_insert_with(|| {
                    adjacent_cells(t, coil.pos, t.book.profile(coil).footprint)
                });
                let Some(p) = spots
                    .iter()
                    .copied()
                    .filter(|p| {
                        !a.positions.contains_key(p)
                            && !crew.posts.iter().any(|post| post.goal == *p)
                    })
                    .min_by_key(|&p| (u.pos.d(p), p))
                else {
                    continue;
                };
                p
            };
            crew.posts.push(Post {
                actor,
                goal,
                linked: !unlinked,
                offer,
            });
            load[index] += 1;
        }
        crew
    }

    pub(crate) fn charge(&self, id: Actor) -> Option<&'a serde_json::Value> {
        self.posts.iter().find(|post| post.actor == id)?.offer
    }

    pub(crate) fn station(self, t: &Turn, a: &mut Activity) {
        for post in self.posts {
            if !available(t, a, post.actor) {
                continue;
            }
            if post.linked {
                a.occupied.insert(post.actor);
            } else {
                a.assignments.insert(
                    post.actor,
                    Assignment::new(FrontRole::Cover, post.goal, 0, 0),
                );
            }
            a.events.push("fortify_crew");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, options::Options, rules::tests::compile, strategic::Intel,
        tracking::Registry,
    };
    use serde_json::{Value, json};

    const BOOK: &str = r#"
[General]
PrerequisiteTech=GATECH
[BuildingTypes]
4=NACNST
5=NAREFN
6=NAHAND
7=NALASR
8=TESLA
9=NABNKR
10=NAFLAK
[InfantryTypes]
10=SHK
11=E2
12=ENGINEER
[E2]
Cost=100
Strength=125
Primary=Vulcan
Occupier=yes
[NABNKR]
CanBeOccupied=yes
CanOccupyFire=yes
MaxNumberOccupants=5
Cost=500
Strength=600
[NAFLAK]
Cost=1000
Strength=500
Primary=AAGun
[AAGun]
Damage=30
Range=12
ROF=12
Projectile=AirOnly
[AirOnly]
AA=yes
AG=no
[ENGINEER]
Cost=500
Strength=75
Engineer=yes
[VehicleTypes]
10=HTNK
[NACNST]
ConstructionYard=yes
Strength=1000
Cost=3000
[NAREFN]
DockUnload=yes
NumberOfDocks=1
Cost=2000
Strength=800
[NAHAND]
Factory=InfantryType
Cost=500
Strength=500
[NALASR]
Cost=500
Strength=400
Power=0
Primary=Vulcan
[Vulcan]
Damage=25
Range=6
ROF=20
Warhead=WH
[WH]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
[TESLA]
Cost=1500
Strength=600
Power=-75
Powered=yes
Primary=Coil
[Coil]
Damage=150
Range=8
ROF=80
Warhead=WH
[SHK]
Strength=130
Cost=500
Speed=4
Primary=Zap
Secondary=AssaultBolt
[Zap]
Damage=50
Range=3
ROF=60
Warhead=WH
[AssaultBolt]
Damage=10
Range=1.83
ROF=25
Warhead=ElectricAssault
[ElectricAssault]
ElectricAssault=yes
[HTNK]
Speed=6
Cost=900
Strength=400
Primary=Vulcan
"#;

    fn run(actions: Value, units: Value, enemies: Value, test: impl FnOnce(&Turn)) {
        let book = compile(BOOK);
        let policy = Options::default().policy;
        let v = json!({
            "tick":300,"frame":4800,"rally":[10,10],
            "buildings":[
                {"id":"yard","type":"NACNST","category":"building","x":10,"y":10,"health":100},
                {"id":"coil","type":"TESLA","category":"building","x":14,"y":10,"health":100}
            ],
            "units":units,"enemies":enemies,"actions":actions,
            "production":[],"terrain":[],"exploredTerrain":[],"neutralBuildings":[],
            "maxOrdersPerStep":64,"economy":{"credits":5000,"powerOutput":300,"powerDrain":50}
        });
        let w = World::read(&v).unwrap();
        let mut g = Geography::default();
        g.atlas.map_hash = "m".repeat(64);
        g.atlas.rules_hash = "b".repeat(64);
        g.atlas.opposite = Some(Cell(60, 10));
        let rows = (8..=12).map(|y| [y, 0, 64, 65, 0]).collect::<Vec<_>>();
        g.import(&json!({"schema":1,"source":g.atlas.map_hash,"rules":g.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
        g.update(&w);
        let ids = Registry::default().advance(&w, &book);
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive.objective = Some(Cell(60, 10));
        let t = Turn {
            w: &w,
            map: &g,
            book: &book,
            intel: &intel,
            ids: &ids,
            policy,
        };
        test(&t);
    }

    #[test]
    fn guns_for_a_siege_wait_for_the_factory_and_its_workers() {
        assert_eq!(stronghold(3, 0, 6), 0, "the factory comes first");
        assert_eq!(stronghold(3, 1, 2), 0, "two workers feed nothing else");
        assert_eq!(stronghold(0, 1, 6), 0, "nobody has come yet");
        assert_eq!(stronghold(2, 1, 4), 2);
        assert_eq!(stronghold(40, 3, 9), RAMPART.len());
    }

    #[test]
    fn requests_adds_ground_defenses_and_electric_crew() {
        let actions = json!([
            {"id":"pbil","kind":"produce","type":"NALASR","category":"defense"},
            {"id":"ptes","kind":"produce","type":"TESLA","category":"defense"},
            {"id":"pshk","kind":"produce","type":"SHK","category":"infantry"}
        ]);
        let units = json!([
            {"id":"shk","type":"SHK","category":"infantry","x":18,"y":10,"health":100,"capabilities":["march"]}
        ]);
        run(actions, units, json!([]), |t| {
            for (power, need_crew) in [(Some(250), false), (Some(-20), true), (None, true)] {
                let mut w = World::read(t.w.view).unwrap();
                w.surplus = power;
                let turn = Turn { w: &w, ..*t };
                let out = requests(
                    &turn,
                    &Investment::default(),
                    &crate::combat::Activity::default(),
                );
                assert!(out.contains(&(214, "NALASR".to_owned())), "{out:?}");
                assert_eq!(
                    out.contains(&(213, "SHK".to_owned())),
                    need_crew,
                    "{power:?} {out:?}"
                );
            }
        });
    }

    #[test]
    fn placement_bias_prefers_the_enemy_facing_arc() {
        let units = json!([]);
        run(json!([]), units, json!([]), |t| {
            let east = bias(t, &Investment::default(), "NALASR", Cell(17, 10));
            let west = bias(t, &Investment::default(), "NALASR", Cell(3, 10));
            let tesla_east = bias(t, &Investment::default(), "TESLA", Cell(17, 10));
            let tesla_west = bias(t, &Investment::default(), "TESLA", Cell(3, 10));
            assert!(east < west, "{east} {west}");
            assert!(tesla_east < tesla_west, "{tesla_east} {tesla_west}");
            assert!(bias(t, &Investment::default(), "NACNST", Cell(17, 10)) == 0);
        });
    }

    #[test]
    fn electric_crew_is_kept_at_the_powered_defense_and_not_sent_forward() {
        let units = json!([
            {"id":"shk","type":"SHK","category":"infantry","x":20,"y":10,"health":100,"capabilities":["march"]},
            {"id":"tank","type":"HTNK","category":"vehicle","x":22,"y":10,"health":100,"capabilities":["march"]}
        ]);
        run(json!([]), units, json!([]), |t| {
            let mut a = Activity::default();
            Crew::select(t, &a).station(t, &mut a);
            let id = t.ids.id(t.w.units[0]);
            let order = a.assignments.get(&id).expect("crew assigned");
            assert_eq!(order.role, FrontRole::Cover);
            assert!(order.goal.d(Cell(14, 10)) <= 1, "{:?}", order.goal);
            let tank = t.ids.id(t.w.units[1]);
            assert!(!a.assignments.contains_key(&tank));
        });
    }

    #[test]
    fn a_single_coil_does_not_reserve_the_whole_infantry_line() {
        let men=(0..8).map(|n|json!({"id":format!("t{n}"),"type":"SHK","category":"infantry","x":16+n,"y":10,"health":100,"capabilities":["march"]})).collect::<Vec<_>>();
        run(json!([]), json!(men), json!([]), |t| {
            for (case, power, limit, expected) in [
                ("online", Some(20), 2, 1),
                ("low", Some(-20), 2, 2),
                ("power lost", Some(-50), 6, 3),
                ("off", Some(50), 0, 0),
                ("unknown", None, 2, 2),
                ("relief", Some(20), 2, 1),
            ] {
                let mut w = World::read(t.w.view).unwrap();
                w.surplus = power;
                let opts = Options::parse(vec![
                    "--tune".into(),
                    format!("economy.tesla_crew={limit}").into(),
                ])
                .unwrap();
                let turn = Turn {
                    w: &w,
                    policy: opts.policy,
                    ..*t
                };
                let first = t.ids.id(t.w.units[0]);
                let second = t.ids.id(t.w.units[1]);
                let mut tasks = Activity::default();
                tasks.occupied.insert(first);
                Crew::select(&turn, &tasks).station(&turn, &mut tasks);
                assert_eq!(tasks.assignments.len(), expected, "{case}");
                assert!(!tasks.assignments.contains_key(&first), "{case}");
                assert_eq!(
                    tasks.assignments.contains_key(&second),
                    expected > 0,
                    "{case}"
                );
                let cells = tasks
                    .assignments
                    .values()
                    .map(|order| order.goal)
                    .collect::<BTreeSet<_>>();
                assert_eq!(cells.len(), expected, "{case} distinct places");
                assert_eq!(tasks.verified, 0, "{case}");
            }
        });
    }

    #[test]
    fn sentries_follow_the_seen_crowd_only_during_a_rush() {
        assert_eq!(rush_target(false, 2, 60), 2);
        assert_eq!(rush_target(true, 2, 0), 2);
        assert_eq!(rush_target(true, 2, 9), 2);
        assert_eq!(rush_target(true, 2, 10), 3);
        assert_eq!(rush_target(true, 2, 15), 3);
        assert_eq!(rush_target(true, 2, 30), 4);
        assert_eq!(rush_target(true, 2, 200), 6);
        // A disabled fortification rule stays disabled.
        assert_eq!(rush_target(true, 0, 200), 0);
    }

    #[test]
    fn a_crowd_at_the_gate_is_one_that_stands_close() {
        let crowd = |n: i32, x: i32, code: &str| {
            let all = (0..n).map(|i| {
                json!({"id":format!("e{i}"),"type":code,"category":"infantry","x":x + i % 4,
                    "y":8 + i % 5,"health":100})
            });
            Value::Array(all.collect())
        };
        let see = |foes: Value| {
            let mut near = false;
            run(json!([]), json!([]), foes, |t| {
                near = Pickets::read(t).at_gate
            });
            near
        };
        assert!(see(crowd(16, 26, "E2")));
        assert!(!see(crowd(15, 26, "E2")), "a patrol");
        assert!(!see(crowd(40, 50, "E2")), "still on their way");
        assert!(!see(crowd(40, 26, "ENGINEER")), "they carry no guns");
    }

    #[test]
    fn only_visible_armed_riflemen_redirect_a_gun() {
        let line = |n: i32, code: &str, x: i32| {
            (0..n).map(|i|
            json!({"id":format!("f{i}"),"type":code,"category":"infantry","x":x,"y":10,"health":100})
        ).collect::<Vec<_>>()
        };
        for (case, n, code, x, intercept) in [
            ("probe", 5, "E2", 19, false),
            ("approach", 6, "E2", 19, true),
            ("distant", 18, "E2", 39, false),
            ("unarmed", 12, "ENGINEER", 19, false),
            ("lost", 0, "E2", 19, false),
            ("return", 8, "E2", 19, true),
        ] {
            run(json!([]), json!([]), json!(line(n, code, x)), |t| {
                let guard = Pickets::read(t);
                let wave = Assault::read(t, "NALASR", &guard);
                assert_eq!(wave.is_some(), intercept, "{case}");
                assert!(Assault::read(t, "NACNST", &guard).is_none(), "{case}");
                if let Some(wave) = wave {
                    let (covered, cost) = wave.coverage(Cell(16, 10), (1, 1));
                    let (absent, miss) = wave.coverage(Cell(3, 10), (1, 1));
                    assert_eq!(covered, 91 * n, "{case}");
                    assert_eq!(absent, 0, "{case}");
                    assert!(cost < miss && miss < 2400, "{case}: {cost} {miss}");
                }
            });
        }
    }

    #[test]
    fn a_flank_battery_closer_than_the_yard_still_needs_a_firing_solution() {
        for x in [20, 23, 34] {
            let foes=(0..10).map(|i|json!({"id":format!("wave{i}"),"type":"E2","category":"infantry","x":x,"y":10,"health":100})).collect::<Vec<_>>();
            run(json!([]), json!([]), json!(foes), |t| {
                let mut v = t.w.view.clone();
                let bases = v["buildings"].as_array_mut().unwrap();
                bases.pop();
                for (i, (x, y)) in [(14, 17), (15, 18), (16, 19)].into_iter().enumerate() {
                    bases.push(json!({"id":format!("side{i}"),"type":"NALASR","category":"building","x":x,"y":y,"health":100}));
                }
                let w = World::read(&v).unwrap();
                let turn = Turn { w: &w, ..*t };
                let line = Pickets::read(&turn);
                assert_eq!((line.posts, line.ready), (3, 0), "wave at {x}");
                assert!(line.urgent(&turn, "NALASR"));
                let wave = Assault::read(&turn, "NALASR", &line).unwrap();
                if x == 34 {
                    let front = wave.coverage(Cell(11, 10), (1, 1)).1;
                    let back = wave.coverage(Cell(1, 10), (1, 1)).1;
                    assert!(front < back && back < 2400, "{front} {back}");
                }
                // A gun down the lane reaches the projected column before
                // the riflemen can shoot the yard, even without a lock now.
                v["buildings"][1]["y"] = 10.into();
                let w = World::read(&v).unwrap();
                assert_eq!(
                    Pickets::read(&Turn { w: &w, ..*t }).ready,
                    usize::from(x <= 23)
                );
            });
        }
    }

    #[test]
    fn a_ready_post_meets_the_approach_without_stealing_an_intercept() {
        use crate::takeover::{Manager, Reserve};
        for (case, n, x, expected) in [
            ("no wave", 0, 32, Reserve::Waiting),
            ("not in range", 16, 29, Reserve::Open),
            ("direct shot", 16, 19, Reserve::Intercept(Cell(16, 10))),
            ("lost contact", 0, 32, Reserve::Waiting),
        ] {
            let foes = (0..n)
                .map(|i| {
                    json!({"id":format!("enemy{i}"),"type":"E2","category":"infantry",
                "x":x,"y":10,"health":100})
                })
                .collect::<Vec<_>>();
            run(json!([]), json!([]), json!(foes), |t| {
                let mut v = t.w.view.clone();
                v["actions"] = json!([{"id":"post","type":"NALASR","category":"defense","kind":"place","x":16,"y":10}]);
                v["production"] = json!([{"type":"NALASR","category":"defense","state":"ready"}]);
                let w = World::read(&v).unwrap();
                let turn = Turn { w: &w, ..*t };
                let mut a = Activity::default();
                let mut tips = Vec::new();
                Manager::default().plan(&turn, &mut a, &mut tips);
                assert_eq!(a.reserve, expected, "{case}");
                crate::economy::plan(
                    &turn,
                    &Default::default(),
                    &Default::default(),
                    Default::default(),
                    &Default::default(),
                    &mut a,
                    &mut tips,
                );
                let orders = crate::execute::resolve(&w, tips);
                if expected == Reserve::Waiting {
                    assert!(orders.is_empty(), "{case} {orders:?}");
                } else {
                    assert_eq!(orders, ["post"], "{case}");
                }
            });
        }
    }

    #[test]
    fn a_possible_flank_shot_yields_to_the_line_but_a_real_one_or_an_intruder_does_not() {
        use crate::takeover::{Manager, Reserve};
        for (case, n, side, at, intercept) in [
            ("mass", 16, "E2", 0, true),
            ("scout", 16, "E2", 0, false),
            ("capture", 16, "ENGINEER", 0, true),
            ("direct", 16, "E2", 1, true),
            ("quiet", 0, "E2", 0, true),
        ] {
            let mut foes = (0..n)
                .map(|i| {
                    json!({"id":format!("v{i}"),"type":"E2","category":"infantry",
                                "x":if case=="mass" {22} else {26},"y":10,"health":100})
                })
                .collect::<Vec<_>>();
            foes.push(
                json!({"id":"side","type":side,"category":"infantry","x":at,"y":10,"health":100}),
            );
            let site = |id: &str, x| json!({"id":id,"type":"NALASR","category":"defense","kind":"place","x":x,"y":10});
            run(
                json!([site("back", 7), site("front", 18)]),
                json!([]),
                json!(foes),
                |t| {
                    let mut v = t.w.view.clone();
                    v["production"] =
                        json!([{"type":"NALASR","category":"defense","state":"ready"}]);
                    let w = World::read(&v).unwrap();
                    let turn = Turn { w: &w, ..*t };
                    let mut a = Activity::default();
                    let mut tips = Vec::new();
                    Manager::default().plan(&turn, &mut a, &mut tips);
                    let front = !intercept || case == "mass";
                    assert_eq!(
                        a.reserve,
                        if intercept {
                            Reserve::Intercept(Cell(if front { 18 } else { 7 }, 10))
                        } else {
                            Reserve::Open
                        },
                        "{case}"
                    );
                    crate::economy::plan(
                        &turn,
                        &Default::default(),
                        &Default::default(),
                        Default::default(),
                        &Default::default(),
                        &mut a,
                        &mut tips,
                    );
                    assert_eq!(
                        crate::execute::resolve(&w, tips),
                        [if front { "front" } else { "back" }],
                        "{case}"
                    );
                },
            );
        }
    }

    #[test]
    fn a_wave_buys_a_real_third_post_even_under_a_different_opening() {
        let actions = json!([
            {"id":"house","kind":"produce","type":"NABNKR","category":"defense"},
            {"id":"sentry","kind":"produce","type":"NALASR","category":"defense"},
            {"id":"flak","kind":"produce","type":"NAFLAK","category":"defense"}]);
        let foes = (0..12)
            .map(|i| {
                json!({"id":format!("e{i}"),"type":"E2","category":"infantry",
            "x":20+i%3,"y":10,"health":100})
            })
            .collect::<Vec<_>>();
        run(actions, json!([]), json!(foes), |t| {
            for (case, crew, online, sentry_at, ready, request) in [
                ("no crew", 0, true, 15, 2, true),
                ("manned", 3, true, 15, 3, false),
                ("power cut", 3, false, 15, 2, true),
                ("off axis", 3, true, 1, 2, true),
                ("crew lost", 0, true, 15, 2, true),
                ("restored", 5, true, 15, 3, false),
            ] {
                let mut v = t.w.view.clone();
                v["buildings"][1]["online"] = json!(online);
                let bases = v["buildings"].as_array_mut().unwrap();
                for (id, code, x, y) in [
                    ("ref", "NAREFN", 9, 10),
                    ("empty", "NABNKR", 15, 9),
                    ("gun", "NALASR", sentry_at, 11),
                    ("aa", "NAFLAK", 11, 8),
                ] {
                    bases.push(
                        json!({"id":id,"type":code,"category":"building","x":x,"y":y,
                        "health":100, "occupants":if id=="empty" {crew} else {0}}),
                    );
                }
                let w = World::read(&v).unwrap();
                let turn = Turn { w: &w, ..*t };
                let a = Activity::default();
                let report = a.assessment.pickets(&turn);
                assert_eq!(report.ready, ready, "{case}");
                assert_eq!(report.urgent(&turn, "NALASR"), request, "{case}");
                assert!(!report.urgent(&turn, "NAFLAK"), "{case}");
                let req = requests(&turn, &Investment::default(), &a);
                assert_eq!(
                    req.iter().any(|(_, c)| c == "NALASR"),
                    request,
                    "{case} {req:?}"
                );
                assert!(!req.iter().any(|(_, c)| c == "NABNKR"), "{case} {req:?}");
            }
        });
    }

    #[test]
    fn a_remote_reserved_or_missing_crew_cannot_promise_a_new_bunker() {
        for (case, count, x, available) in [
            ("near", 3, 11, true),
            ("thin", 2, 11, false),
            ("away", 5, 40, false),
            ("back", 4, 12, true),
        ] {
            let crew = (0..count)
                .map(|i| {
                    json!({"id":format!("u{i}"),"type":"E2","category":"infantry",
                "x":x,"y":10+i,"health":100,"capabilities":["garrison"]})
                })
                .collect::<Vec<_>>();
            run(json!([]), json!(crew), json!([]), |t| {
                let mut tasks = Activity::default();
                assert_eq!(pickets::crew(t, &tasks), available, "{case}");
                tasks.occupied.extend(t.ids.units.keys().copied());
                assert!(!pickets::crew(t, &tasks), "{case}");
            });
        }
    }

    #[test]
    fn bunkers_and_guns_take_turns() {
        assert!(housed(0, 0));
        assert!(!housed(1, 1));
        assert!(housed(1, 2));
        assert!(!housed(2, 3));
    }

    #[test]
    fn a_battery_gathers_on_the_side_of_the_enemy() {
        let core = Cell(38, 89);
        let p = post(core, Cell(86, 45));
        assert!(p.0 > core.0 && p.1 < core.1 && p.d(core) <= 36, "{p:?}");
        assert!(seat(p, p) < seat(Cell(p.0 + 3, p.1), p));
        // A gun that already stands behind the core attracts nothing.
        assert!(seat(p, p) + 1_500 < seat(Cell(33, 94), p));
        // An enemy on top of the core leaves no direction, and no panic.
        assert_eq!(post(core, core), core);
    }
}
