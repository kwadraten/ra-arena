//! Very short rally detours. Only borrowed public attack commands can enter
//! the estimator. Ordinary target selection stays untouched on rejection.
use super::*;
use crate::fronts::Role;

pub(in crate::combat) fn distance(
    from: Cell,
    at: Cell,
    size: (i32, i32),
    arcing: bool,
    range: i32,
) -> (i32, i32) {
    let (w, h) = size;
    let dx = (from.0 - at.0) * SCALE + (1 - w) * SCALE / 2;
    let dy = (from.1 - at.1) * SCALE + (1 - h) * SCALE / 2;
    let center = ((i64::from(dx).pow(2) + i64::from(dy).pow(2)) as u64).isqrt() as i32;
    let radius = if arcing { 0 } else { (w + h) * 64 };
    (center, (center - radius - range).max(0))
}

pub(super) fn upper(full: i32, hp: Option<i32>) -> i32 {
    hp.and_then(|pct| crate::calibration::bucket(full, pct))
        .map_or(full, |(_, hi)| hi)
}

fn near(kind: Kind, health: Option<i32>, gap: i32, speed: i32) -> bool {
    let kind_ok = match kind {
        Kind::Defense => true,
        Kind::Factory | Kind::Barracks | Kind::Yard => {
            health.is_some_and(|v| (0..=55).contains(&v))
        }
        _ => false,
    };
    kind_ok && gap <= 2 * SCALE && gap <= speed.saturating_mul(64)
}

pub(super) fn safe(choice: breach::Choice, n: usize) -> bool {
    choice.first.is_some()
        && choice.score > 0
        && choice.survivors * 2 > n
        && choice.eta <= 480
        && (choice.score_by_case[1] > 0 || choice.eta <= 240 && choice.loss == 0)
}

/// Leaving center range by one cell can empty a rally member's normal menu.
/// Restore only short candidates. The cached cooldown is unavailable for
/// these omitted actors. Charge one reload, capped at 60 simulation frames.
pub(super) fn join<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    fighters: &mut Vec<Fighter<'a>>,
) -> BTreeSet<Actor> {
    let mut added = BTreeSet::new();
    for (&id, order) in a.assignments.iter().take(80) {
        if order.role != Role::Rally
            || a.occupied.contains(&id)
            || fighters.iter().any(|f| f.id == id)
        {
            continue;
        }
        let Some(u) = t.ids.get(id) else {
            continue;
        };
        if !combatant(t.book, u.code) || u.category != "vehicle" || a.riders.contains_key(&id) {
            continue;
        }
        let stats = t.book.get(
            u.code,
            u.category,
            num(u.raw, "veterancy").unwrap_or(0),
            None,
        );
        let f = Fighter {
            id,
            u,
            stats,
            targets: Vec::new(),
            ready: stats.primary.reload.clamp(0, 60),
            cross: false,
        };
        if let Some(f) = extend(t, a, &f, None) {
            fighters.push(f);
            added.insert(id);
            if added.len() == breach::MAX_UNITS {
                break;
            }
        }
    }
    added
}

pub(super) fn extend<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    f: &Fighter<'a>,
    anchor: Option<Target>,
) -> Option<Fighter<'a>> {
    if a.assignments.get(&f.id)?.role != Role::Rally
        || f.stats.speed <= 0
        || f.u.hp.is_none_or(|hp| hp < 40)
        || f.targets.iter().any(|&x| emergency(f, x))
        || f.targets.len() >= 48
    {
        return None;
    }
    let mut extra = Vec::new();
    for o in t.w.actions(f.u).take(256) {
        if o["kind"] != "attack" {
            continue;
        }
        let Some(e) = t.intel.by_id(text(o, "target")) else {
            continue;
        };
        if !e.stats.building
            && anchor.is_none()
            && emergency(
                f,
                OptionHit {
                    t: e,
                    intent: Intent::Offered(o),
                    h: f.stats.hit(&e.stats),
                    d: point(f.u.pos).distance(point(e.center())),
                    score: 0,
                },
            )
        {
            return None;
        }
        if !e.enemy
            || anchor
                .is_some_and(|anchor| !same_owner(e, anchor) || e.center().d(anchor.center()) > 324)
            || !e.stats.building
            || e.chain < -e.value
            || a.assault_sites.contains(&e.center())
            || f.targets.iter().any(|c| c.t.object.id == e.object.id)
        {
            continue;
        }
        let h = f.stats.hit(&e.stats);
        let (d, gap) = distance(
            f.u.pos,
            e.center(),
            e.stats.footprint,
            f.stats.primary.arcing,
            h.range,
        );
        if d < h.min
            || !near(class(t.book, e), e.object.hp, gap, f.stats.speed)
            || gap > 0 && t.intel.knowledge.avoid(f.u.pos, e.center())
        {
            continue;
        }
        let c = OptionHit {
            t: e,
            intent: Intent::Offered(o),
            h,
            d: point(f.u.pos).distance(point(e.center())),
            score: e.priority(),
        };
        if usable(f, c)
            && pursuit::Duty::for_actor(t, a, f.id, f.stats).is_none_or(|d| d.extra(t, a, f, c))
        {
            extra.push(c);
            if extra.len() >= 3 || f.targets.len() + extra.len() >= 48 {
                break;
            }
        }
    }
    if extra.is_empty() {
        return None;
    }
    let mut targets = f.targets.clone();
    targets.extend(extra);
    Some(Fighter {
        id: f.id,
        u: f.u,
        stats: f.stats,
        targets,
        ready: f.ready,
        cross: f.cross,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rules::Book, strategic::Intel, tracking::Registry, world::World};
    use serde_json::{Value, json};

    fn test_book() -> Book {
        crate::rules::tests::compile(
            r#"
[VehicleTypes]
1=HTNK
[InfantryTypes]
1=SCOUT
[BuildingTypes]
1=GAWEAP
2=NASAM
3=GAPOWR
[HTNK]
Primary=Gun
Speed=7
Strength=300
Cost=700
[SCOUT]
Speed=8
Strength=100
Cost=200
[Gun]
Damage=400
Range=5
ROF=50
[GAWEAP]
Factory=UnitType
Strength=1000
Cost=2000
[NASAM]
Primary=Flak
Power=-50
Powered=yes
Strength=600
Cost=600
[Flak]
Damage=5
Range=5
ROF=50
[GAPOWR]
Power=200
Strength=750
Cost=800
"#,
        )
    }

    macro_rules! with_turn {
        ($v:expr, $book:expr, |$t:ident| $body:expr) => {{
            let b: Book = $book;
            let w = World::read($v).unwrap();
            let mut map = crate::geography::Geography::default();
            map.update(&w);
            let ids = Registry::default().advance(&w, &b);
            let intel = Intel::read(&w, &b, Default::default());
            let $t = &Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &b,
                policy: Default::default(),
            };
            $body
        }};
    }

    fn view(unit_x: i32, enemies: Value, actions: Value) -> Value {
        json!({"tick":0,"frame":0,"rally":[10,7],"maxOrdersPerStep":8,
            "units":[{"id":"tank","type":"HTNK","category":"vehicle","x":unit_x,"y":7,"health":100,"capabilities":["march","attack_march"]}],
            "buildings":[{"id":"yard","type":"GACNST","category":"building","x":5,"y":7,"health":100}],
            "production":[],"neutralBuildings":[],"actions":actions,"terrain":[],"exploredTerrain":[],
            "players":[{"own":true,"country":"Russia"}],"enemies":enemies,
            "economy":{"credits":5000,"powerOutput":200,"powerDrain":100}})
    }

    #[test]
    fn defense_unlock_prices_the_protected_factory_behind_it() {
        let v = view(
            10,
            json!([
                {"id":"tower","type":"NASAM","category":"building","owner":"foe","x":14,"y":7,"health":100},
                {"id":"factory","type":"GAWEAP","category":"building","owner":"foe","x":16,"y":7,"health":100}
            ]),
            json!([]),
        );
        let unlock = with_turn!(&v, test_book(), |t| {
            let tower = *t
                .intel
                .targets
                .iter()
                .find(|e| e.object.id == "tower")
                .unwrap();
            follow_unlock(t, &Activity::default(), tower)
        });
        assert!(unlock >= 1550, "{unlock}");
    }

    #[test]
    fn candidate_list_reserves_a_slot_for_high_value_follow_on() {
        let v = view(
            10,
            json!([
                {"id":"power","type":"GAPOWR","category":"building","owner":"foe","x":14,"y":7,"health":100},
                {"id":"factory","type":"GAWEAP","category":"building","owner":"foe","x":20,"y":7,"health":100}
            ]),
            json!([]),
        );
        let chosen = with_turn!(&v, test_book(), |t| {
            let power = *t
                .intel
                .targets
                .iter()
                .find(|e| e.object.id == "power")
                .unwrap();
            let factory = *t
                .intel
                .targets
                .iter()
                .find(|e| e.object.id == "factory")
                .unwrap();
            let mut ranked = vec![(10, 100, power); 8];
            ranked.push((1, 0, factory));
            select_sites(t, ranked)
                .into_iter()
                .filter_map(|e| (e.object.id == "factory").then_some(e.object.id))
                .collect::<Vec<_>>()
        });
        assert_eq!(chosen, ["factory"]);
    }

    #[test]
    fn single_defense_without_primary_building_or_rally_join_is_grouped() {
        let v = view(
            10,
            json!([
                {"id":"scout","type":"SCOUT","category":"infantry","owner":"foe","x":13,"y":7,"health":100},
                {"id":"tower","type":"NASAM","category":"building","owner":"foe","x":15,"y":7,"health":100}
            ]),
            json!([
                {"id":"hit_scout","kind":"attack","unit":"tank","target":"scout"},
                {"id":"hit_tower","kind":"attack","unit":"tank","target":"tower"}
            ]),
        );
        let (_, picked, reports) = with_turn!(&v, test_book(), |t| {
            let u = t.w.units[0];
            let id = t.ids.id(u);
            let s = t.book.profile(u);
            let all = crate::combat::attack(t.book, u, s, t.w, t.intel, t.policy);
            let scout = *all.iter().find(|c| c.t.object.id == "scout").unwrap();
            let tower = *all.iter().find(|c| c.t.object.id == "tower").unwrap();
            let f = Fighter {
                id,
                u,
                stats: s,
                targets: vec![scout, tower],
                ready: 0,
                cross: false,
            };
            let mut fighters = vec![f];
            let a = Activity::default();
            let mut report = Report::default();
            let rec = Recommendation::prepare(t, &a, &mut fighters, &mut report);
            (
                id,
                rec.primary.get(&id).map(|c| c.t.object.id.to_owned()),
                report.breach.len(),
            )
        });
        assert_eq!(picked.as_deref(), Some("tower"));
        assert_eq!(reports, 0);
    }

    #[test]
    fn factory_edge_reachable_from_rally_but_not_distant_or_arcing() {
        let gap = |p, arc| distance(p, Cell(38, 70), (3, 5), arc, 5 * SCALE).1;
        assert_eq!(gap(Cell(40, 77), false), 0);
        assert!(gap(Cell(40, 77), true) > 0);
        assert!(near(Kind::Factory, Some(35), gap(Cell(40, 77), false), 12));
        assert!(!near(Kind::Factory, Some(35), gap(Cell(40, 82), false), 12));
        assert!(!near(Kind::Factory, Some(35), SCALE, 2));
        assert!(!near(Kind::Factory, None, 0, 12));
        assert!(!near(Kind::Yard, Some(85), 0, 12));
        assert!(near(Kind::Defense, Some(10), 0, 12));
        assert!(near(Kind::Defense, Some(100), 0, 12));
        assert!(!near(Kind::Defense, Some(100), SCALE, 2));
        assert!(!near(Kind::Defense, Some(100), 2 * SCALE + 1, 12));
    }
    #[test]
    fn single_observation_is_not_a_commitment() {
        let mut c = breach::Choice {
            eta: 32,
            score: 240,
            score_by_case: [240; 3],
            survivors: 1,
            ..Default::default()
        };
        assert!(!safe(c, 1));
        c.first = Some(0);
        assert!(safe(c, 1));
        c.eta = 481;
        assert!(!safe(c, 1));
        c.eta = 240;
        c.score_by_case[1] = -400;
        c.loss = 400;
        assert!(!safe(c, 1));
        assert_eq!(upper(1000, Some(36)), 1000);
    }

    #[test]
    fn full_health_defense_can_join_from_rally() {
        use crate::{
            fronts::{Assignment, Role},
            rules::{Book, tests::compile},
            strategic::Intel,
            tracking::Registry,
            world::World,
        };
        use serde_json::json;
        let b: Book = compile(
            r#"
[VehicleTypes]
1=HTNK
[BuildingTypes]
1=NASAM
[HTNK]
Primary=Gun
Speed=7
Strength=300
Cost=700
[Gun]
Damage=100
Range=5
ROF=50
[NASAM]
Primary=Flak
Power=-50
Powered=yes
Strength=600
Cost=600
[Flak]
Damage=5
Range=5
ROF=50
"#,
        );
        let v = json!({"tick":0,"frame":0,"rally":[10,7],"maxOrdersPerStep":8,
            "units":[{"id":"tank","type":"HTNK","category":"vehicle","x":10,"y":7,"health":100,"capabilities":["march","attack_march"]}],
            "buildings":[{"id":"yard","type":"GACNST","category":"building","x":5,"y":7,"health":100}],
            "production":[],"neutralBuildings":[],"actions":[{"id":"hit","kind":"attack","unit":"tank","target":"tower"}],
            "terrain":[],"exploredTerrain":[],"players":[{"own":true,"country":"Russia"}],
            "enemies":[{"id":"tower","type":"NASAM","category":"building","owner":"foe","x":14,"y":7,"health":100}],
            "economy":{"credits":5000,"powerOutput":200,"powerDrain":100}});
        let w = World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = Registry::default().advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &b,
            policy: Default::default(),
        };
        let id = ids.id(w.units[0]);
        let mut a = Activity::default();
        a.assignments
            .insert(id, Assignment::new(Role::Rally, Cell(10, 7), 0, 0));
        let mut fighters = vec![];
        let joined = join(&t, &a, &mut fighters);
        assert!(joined.contains(&id));
        assert_eq!(fighters.len(), 1);
        assert_eq!(fighters[0].targets[0].t.object.id, "tower");
    }
    #[test]
    fn positive_average_does_not_justify_long_exposure() {
        let mut c = breach::Choice {
            first: Some(0),
            eta: 320,
            survivors: 3,
            score: 100,
            score_by_case: [1000, -100, -100],
            ..Default::default()
        };
        assert!(!safe(c, 3));
        c.score_by_case[1] = 100;
        assert!(safe(c, 3));
        c.survivors = 1;
        assert!(!safe(c, 3));
        assert_eq!(upper(1000, Some(35)), 399);
        assert_eq!(upper(1000, Some(0)), 49);
        assert_eq!(upper(1000, None), 1000);
    }
}
