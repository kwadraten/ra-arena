pub mod ledger;
pub mod paths;
use crate::world::*;
use serde_json::Value;
use std::collections::BTreeSet;

// References are borrowed from a single decoded view. No intent outlives the turn.
#[derive(Clone, Copy)]
pub enum Intent<'a> {
    Offered(&'a Value),
    Route(Object<'a>, Cell, bool),
    Stance(Object<'a>, &'static str),
    Interact(Object<'a>, &'static str, Object<'a>),
    /// Fire at a cell in range, seen or not.
    Shell(Object<'a>, Cell),
    Drop(&'a str, Cell),
}
pub type Plan<'a> = Vec<(u8, Intent<'a>)>;
pub fn withhold_entry(plan: &mut Plan) {
    plan.retain(|(_, i)| !matches!(i, Intent::Offered(a) if text(a,"kind")=="infiltrate"));
}

#[cfg(test)]
#[test]
fn withheld_entry_keeps_the_disguise_and_other_jobs() {
    let actions = serde_json::json!([{"kind":"infiltrate"},{"kind":"capture"},{"kind":"disguise"},{"kind":"infiltrate"}]);
    let mut plan = actions
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (220, Intent::Offered(a)))
        .collect::<Vec<_>>();
    withhold_entry(&mut plan);
    let kept = plan
        .iter()
        .filter_map(|(_, i)| {
            if let Intent::Offered(a) = i {
                Some(text(a, "kind"))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(kept, ["capture", "disguise"]);
}

type Channel<'a> = (&'static str, &'a str);

// Navigation and final dispatch must agree on which orders can actually
// consume an actor. An unsupported stance is not a reason to skip a route.
fn encode<'a>(w: &World, i: Intent<'a>) -> Option<(Channel<'a>, String)> {
    let (channel, order) = match i {
        Intent::Offered(a) => {
            let id = text(a, "id");
            let kind = text(a, "kind");
            if kind == "wait" || id == "wait" {
                return None;
            }
            let unit = text(a, "unit");
            let category = text(a, "category");
            let ch = if kind == "detonate" {
                let target = text(a, "target");
                if !w.enemy(target) {
                    return None;
                }
                ("actor", target)
            } else if matches!(kind, "produce" | "place" | "hold" | "cancel" | "resume") {
                if !matches!(
                    category,
                    "building" | "defense" | "vehicle" | "infantry" | "aircraft" | "naval"
                ) {
                    return None;
                }
                ("queue", category)
            } else {
                if !w.units.iter().chain(&w.bases).any(|o| o.id == unit) {
                    return None;
                }
                ("actor", unit)
            };
            (ch, id.to_owned())
        }
        Intent::Route(u, Cell(x, y), attack) => {
            let k = if attack { "attack_march" } else { "march" };
            if !w.view["exploredTerrain"].is_array()
                || !u.can(k)
                || !(0..512).contains(&x)
                || !(0..512).contains(&y)
                || !w.units.iter().any(|o| o.id == u.id)
            {
                return None;
            }
            (
                ("actor", u.id),
                format!("r:{}:{k}:{}:{x}:{y}", w.tick, u.id),
            )
        }
        Intent::Stance(u, k) => {
            let own = match k {
                "primary_factory" => w.bases.iter().any(|b| b.id == u.id),
                "guard" | "stop" | "scatter" => w.units.iter().any(|o| o.id == u.id),
                _ => false,
            };
            if !own || !u.can(k) {
                return None;
            }
            (("actor", u.id), format!("r:{}:{k}:{}", w.tick, u.id))
        }
        Intent::Interact(u, k, t) => {
            if !u.can(k) || !w.units.iter().any(|o| o.id == u.id) || u.id == t.id {
                return None;
            }
            let own = w.bases.iter().any(|o| o.id == t.id);
            let ours = own || w.units.iter().any(|o| o.id == t.id);
            let visible = w.targets.get(t.id);
            let allowed = match k {
                "enter" | "recycle" => own,
                "guard_target" => ours,
                "move_target" => ours || visible.is_some(),
                "garrison" => {
                    own || visible.is_some_and(|o| !w.enemy(o.id) && o.category == "building")
                }
                "plant_c4" => visible.is_some_and(|o| w.enemy(o.id) && o.category == "building"),
                "attack_move_target" => w.enemy(t.id),
                _ => false,
            };
            if !allowed {
                return None;
            }
            (
                ("actor", u.id),
                format!("r:{}:{k}:{}:{}", w.tick, u.id, t.id),
            )
        }
        Intent::Shell(u, Cell(x, y)) => {
            let k = if w.bases.iter().any(|b| b.id == u.id) {
                "turret_fire"
            } else if w.units.iter().any(|o| o.id == u.id) {
                "fire_ground"
            } else {
                return None;
            };
            let map = 0..512;
            if !u.can(k) || !map.contains(&x) || !map.contains(&y) || u.pos == Cell(x, y) {
                return None;
            }
            (
                ("actor", u.id),
                format!("r:{}:{k}:{}:{x}:{y}", w.tick, u.id),
            )
        }
        Intent::Drop(code, Cell(x, y)) => {
            if !valid(code)
                || !(0..512).contains(&x)
                || !(0..512).contains(&y)
                || !list(w.view, "superweapons")
                    .iter()
                    .any(|s| s["type"] == code && s["target"] == "cell")
            {
                return None;
            }
            (
                ("special", ""),
                format!("r:{}:superweapon:{code}:{x}:{y}", w.tick),
            )
        }
    };
    (order.len() <= 96).then_some((channel, order))
}

pub(super) fn recipient<'a>(w: &World, i: Intent<'a>) -> Option<&'a str> {
    let (("actor", alias), _) = encode(w, i)? else {
        return None;
    };
    Some(alias)
}

pub fn resolve(w: &World, mut plan: Plan) -> Vec<String> {
    plan.sort_by_key(|(priority, _)| std::cmp::Reverse(*priority));
    let mut used = BTreeSet::new();
    let mut orders = vec![];
    for (_, i) in plan {
        if orders.len() >= w.limit {
            break;
        }
        if let Some((channel, order)) = encode(w, i)
            && used.insert(channel)
        {
            orders.push(order);
        }
    }
    orders
}

/// Commands surviving actor arbitration, joint actions and the command limit.
/// The map is local to this view. Its keys are observed tracks, never aliases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issued {
    Move(Cell),
    March(Cell, bool),
    Other,
}
pub type Dispatch = std::collections::BTreeMap<ares_tasks::Actor, Issued>;
pub fn dispatched(t: &crate::combat::Turn, orders: &[String]) -> Dispatch {
    use std::collections::BTreeMap;
    let mut dynamic = BTreeMap::new();
    let mut candidates = BTreeSet::new();
    for token in orders {
        if !token.starts_with("r:") {
            candidates.insert(token.as_str());
            continue;
        }
        let mut fields = token.split(':').skip(2);
        let (Some(kind), Some(alias)) = (fields.next(), fields.next()) else {
            continue;
        };
        if kind == "superweapon" {
            continue;
        }
        let mut sent = Issued::Other;
        if matches!(
            kind,
            "march" | "attack_march" | "march_path" | "attack_march_path"
        ) && let (Some(x), Some(y)) = (fields.next(), fields.next())
            && let (Ok(x), Ok(y)) = (x.parse(), y.parse())
        {
            sent = Issued::March(
                Cell(x, y),
                matches!(kind, "attack_march" | "attack_march_path"),
            );
        }
        dynamic.insert(alias, sent);
    }
    let mut result = Dispatch::new();
    if dynamic.is_empty() && candidates.is_empty() {
        return result;
    }
    for (&id, &u) in &t.ids.units {
        if let Some(&cmd) = dynamic.get(u.id) {
            result.insert(id, cmd);
        } else if !candidates.is_empty()
            && let Some(a) = t.w.actions(u).find(|a| candidates.contains(text(a, "id")))
        {
            let cmd = if a["kind"] == "move" {
                Cell::at(a).map_or(Issued::Other, Issued::Move)
            } else {
                Issued::Other
            };
            result.insert(id, cmd);
        }
    }
    result
}

#[cfg(test)]
#[test]
fn a_blind_shot_needs_the_ability_and_another_cell() {
    let can = serde_json::json!(["fire_ground", "turret_fire"]);
    let v = serde_json::json!({"tick":4,"frame":64,"rally":[5,5],"actions":[],"enemies":[],
        "neutralBuildings":[],"production":[],"terrain":[],
        "units":[{"id":"v","type":"V3","category":"vehicle","x":5,"y":5,"health":100,"capabilities":can},
            {"id":"w","type":"HTNK","category":"vehicle","x":6,"y":5,"health":100,"capabilities":[]}],
        "buildings":[{"id":"g","type":"GTGCAN","category":"building","x":9,"y":9,"health":100,"capabilities":can}]});
    let w = World::read(&v).unwrap();
    let shot = |u: Object, p| encode(&w, Intent::Shell(u, p)).map(|x| x.1);
    let (v3, tank, gun) = (w.units[0], w.units[1], w.bases[0]);
    assert_eq!(
        shot(v3, Cell(20, 8)).as_deref(),
        Some("r:4:fire_ground:v:20:8")
    );
    assert_eq!(
        shot(gun, Cell(20, 8)).as_deref(),
        Some("r:4:turret_fire:g:20:8")
    );
    assert_eq!(shot(tank, Cell(20, 8)), None);
    assert_eq!(shot(v3, v3.pos), None);
    assert_eq!(shot(v3, Cell(512, 8)), None);
}
