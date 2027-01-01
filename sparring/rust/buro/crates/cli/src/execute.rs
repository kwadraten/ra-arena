pub(crate) mod blow;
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

fn board_unit<'a>(w: &World<'a>, u: Object) -> Option<Object<'a>> {
    w.units
        .iter()
        .copied()
        .find(|o| o.id == u.id && std::ptr::eq(o.raw, u.raw))
}

// passengerSizeUsed is omitted when it equals the passenger count.
fn board_load(car: Object) -> Option<(i32, i32)> {
    let n = car.occupants()?;
    let capacity = num(car.raw, "capacity")?;
    let used = match car.raw.get("passengerSizeUsed") {
        None => n,
        Some(_) => num(car.raw, "passengerSizeUsed")?,
    };
    (used >= n && used < capacity && (n > 0 || used == 0)).then_some((capacity, used))
}

// Board and repair share a limited offer list. The current passenger's
// board capability also authorizes a direct order to an own transport.
fn boarding<'a>(
    t: &crate::combat::Turn<'_, 'a>,
    rider: Object,
    car: Object,
    sent: Option<&[String]>,
) -> Option<Intent<'a>> {
    let rider = board_unit(t.w, rider)?;
    let car = board_unit(t.w, car)?;
    if rider.id == car.id {
        return None;
    }
    let selected = |id: &str| sent.is_none_or(|orders| orders.iter().any(|s| s == id));
    if let Some(a) =
        t.w.actions(rider)
            .find(|o| o["kind"] == "board" && o["target"] == car.id && selected(text(o, "id")))
    {
        return Some(Intent::Offered(a));
    }
    if !rider.can("board") {
        return None;
    }
    let (capacity, used) = board_load(car)?;
    let v = t.book.profile(car);
    let p = t.book.profile(rider);
    if !v.may_board(&p) || p.size > capacity.min(v.seats) - used {
        return None;
    }
    let intent = Intent::Interact(rider, "board", car);
    let (_, token) = encode(t.w, intent)?;
    selected(&token).then_some(intent)
}

pub(crate) fn board<'a>(
    t: &crate::combat::Turn<'_, 'a>,
    rider: Object,
    car: Object,
) -> Option<Intent<'a>> {
    boarding(t, rider, car, None)
}

/// Issuance only. A later own-cargo observation confirms boarding.
pub(crate) fn board_sent(
    t: &crate::combat::Turn,
    rider: Object,
    car: Object,
    orders: &[String],
) -> bool {
    boarding(t, rider, car, Some(orders)).is_some()
}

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
                "board" => {
                    board_unit(w, u).is_some() && board_unit(w, t).and_then(board_load).is_some()
                }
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

pub fn resolve(w: &World, plan: Plan) -> Vec<String> {
    resolve_if(w, plan, |_| true)
}

/// Consult shared costs only after the command is legal and its actor or
/// queue is free. Declining leaves both the channel and the order slot free.
pub(crate) fn resolve_if<'a>(
    w: &World,
    mut plan: Plan<'a>,
    mut admit: impl FnMut(Intent<'a>) -> bool,
) -> Vec<String> {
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
            if admit(i) {
                orders.push(order);
            } else {
                used.remove(&channel);
            }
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
    Guard,
    Stop,
    /// A specific offered toggle survived arbitration. This does not
    /// establish the resulting posture, which needs another observation.
    Deploy,
    /// A command to enter this owned building, not a confirmed repair.
    Enter(Cell),
    Fire(Option<Cell>),
    Other,
}
pub type Dispatch = std::collections::BTreeMap<buro_tasks::Actor, Issued>;
impl Issued {
    /// A command issued by a different controller can be evasive. Only
    /// count it toward this column if its first leg really closes distance.
    pub(crate) fn advances(self, from: Cell, goal: Cell, foreign: bool) -> bool {
        match self {
            Self::March(step, _) => !foreign || step.d(goal) < from.d(goal),
            Self::Fire(Some(p)) => p.d(goal) <= 22 * 22,
            _ => false,
        }
    }
}

pub fn dispatched(t: &crate::combat::Turn, orders: &[String]) -> Dispatch {
    receipts(
        t.w,
        orders,
        t.ids.units.iter().map(|(&id, &unit)| (id, unit)),
    )
}

/// Decode the final command (including any path expansion) once for each
/// recipient. Ignore old ticks even if the engine has reused an alias.
pub(crate) fn receipts<'a>(
    w: &World,
    orders: &[String],
    units: impl IntoIterator<Item = (buro_tasks::Actor, Object<'a>)>,
) -> Dispatch {
    use std::collections::BTreeMap;
    let hostile = |id: &str| w.targets.get(id).filter(|o| w.enemy(o.id)).map(|o| o.pos);
    let building = |id: &str| w.bases.iter().find(|b| b.id == id).map(|b| b.pos);
    let mut dynamic = BTreeMap::new();
    let mut candidates = BTreeSet::new();
    for token in orders {
        let Some(request) = token.strip_prefix("r:") else {
            candidates.insert(token.as_str());
            continue;
        };
        let mut fields = request.split(':');
        if fields.next().and_then(|s| s.parse::<u32>().ok()) != Some(w.tick) {
            continue;
        }
        let (Some(kind), Some(alias)) = (fields.next(), fields.next()) else {
            continue;
        };
        let cmd = match kind {
            "superweapon" => continue,
            "march" | "attack_march" | "march_path" | "attack_march_path" => {
                let mut coord = || {
                    fields
                        .next()
                        .and_then(|s| s.parse::<i32>().ok())
                        .filter(|v| (0..512).contains(v))
                };
                let (Some(x), Some(y)) = (coord(), coord()) else {
                    continue;
                };
                Issued::March(Cell(x, y), kind.starts_with("attack_"))
            }
            "guard" => Issued::Guard,
            "stop" => Issued::Stop,
            "enter" => {
                let Some(at) = fields.next().and_then(building) else {
                    continue;
                };
                if fields.next().is_some() {
                    continue;
                }
                Issued::Enter(at)
            }
            "attack_move_target" => Issued::Fire(fields.next().and_then(hostile)),
            _ => Issued::Other,
        };
        dynamic.insert(alias, cmd);
    }
    let mut result = Dispatch::new();
    if dynamic.is_empty() && candidates.is_empty() {
        return result;
    }
    for (id, u) in units {
        if let Some(&cmd) = dynamic.get(u.id) {
            result.insert(id, cmd);
        } else if !candidates.is_empty()
            && let Some(action) = w.actions(u).find(|a| candidates.contains(text(a, "id")))
        {
            let cmd = match text(action, "kind") {
                "move" => Cell::at(action).map_or(Issued::Other, Issued::Move),
                "attack" => Issued::Fire(hostile(text(action, "target"))),
                "force_attack" => {
                    Issued::Fire(hostile(text(action, "target")).or_else(|| Cell::at(action)))
                }
                "guard" => Issued::Guard,
                "stop" => Issued::Stop,
                "deploy" => Issued::Deploy,
                "enter" => {
                    let Some(at) = building(text(action, "target")) else {
                        continue;
                    };
                    Issued::Enter(at)
                }
                _ => Issued::Other,
            };
            result.insert(id, cmd);
        }
    }
    result
}

#[cfg(test)]
#[test]
fn an_enter_receipt_needs_this_ticks_owned_service_target() {
    use buro_tasks::Actor;
    let v = serde_json::json!({"tick":4,"frame":64,"rally":[5,5],"actions":[],"maxOrdersPerStep":2,
        "enemies":[{"id":"enemy","type":"NADEPT","category":"building","owner":"P2","x":3,"y":8,"health":100}],
        "neutralBuildings":[],"production":[],"terrain":[],
        "units":[{"id":"v","type":"HTNK","category":"vehicle","x":5,"y":5,"health":40,"capabilities":["enter"]}],
        "buildings":[{"id":"pad","type":"NADEPT","category":"building","x":9,"y":8,"health":100}]});
    let w = World::read(&v).unwrap();
    let u = w.units[0];
    let id = Actor(17);
    let received = |orders: &[String]| receipts(&w, orders, [(id, u)]);
    for token in [
        "r:3:enter:v:pad",
        "r:4:enter:v:enemy",
        "r:4:enter:v:gone",
        "r:4:enter:v",
        "r:4:enter:v:pad:extra",
        "r:4:enter:old:pad",
    ] {
        assert!(received(&[token.to_owned()]).is_empty(), "{token}");
    }
    let sent = resolve(&w, vec![(239, Intent::Interact(u, "enter", w.bases[0]))]);
    assert_eq!(sent, ["r:4:enter:v:pad"]);
    assert_eq!(received(&sent).get(&id), Some(&Issued::Enter(Cell(9, 8))));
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
