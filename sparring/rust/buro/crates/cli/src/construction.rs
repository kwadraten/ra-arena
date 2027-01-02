//! Owned MCVs may be delivered, captured or collected. A submitted deploy
//! reserves the footprint until the vehicle is replaced by the expected yard.
use crate::{
    combat::{Activity, Turn},
    execute::{Dispatch, Intent, Issued, Plan},
    rules::Kind,
    world::*,
};
use buro_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};

/// The factory floor belongs to the engine's delivery mission.
/// Issuing even a combat march here can interrupt the release track.
pub(crate) fn protect_products(t: &Turn, a: &mut Activity) {
    if !t.policy.knobs.on("factory-exit") || t.ids.unloading.is_empty() {
        return;
    }
    let before = a.occupied.len();
    a.occupied.extend(
        t.ids
            .units
            .iter()
            .filter_map(|(&id, u)| t.ids.unloading.contains(u.id).then_some(id)),
    );
    if a.occupied.len() > before {
        a.events.push("factory_unloading");
    }
}

pub(crate) fn preserve_unload(t: &Turn, plan: &mut Plan) {
    if t.policy.knobs.on("factory-exit") && !t.ids.unloading.is_empty() {
        plan.retain(|(_, intent)| {
            crate::execute::recipient(t.w, *intent)
                .is_none_or(|alias| !t.ids.unloading.contains(alias))
        });
    }
}

#[derive(Default)]
pub struct Construction {
    pending: BTreeMap<Actor, Attempt>,
    exits: BTreeMap<Cell, Exit>,
    stepped: BTreeMap<Actor, u32>,
    duck: crate::duck::Duck,
}

struct Exit {
    code: String,
    kind: &'static str,
    tick: u32,
    frame: u32,
}

struct Attempt {
    origin: Cell,
    code: String,
    frame: u32,
}

/// A turn can take up to 96 frames. The journey must not move the vehicle
/// while it is turning. An idle yard may retry a legal deploy after 48.
const TURNING: u32 = 96;

/// One frame's reservations. A proposed site keeps traffic away but has no
/// age. Only Construction can publish a turn from a previous dispatch.
#[derive(Default)]
pub(crate) struct Deployments {
    pub(crate) departures: crate::extension::Departures,
    sites: BTreeMap<Actor, (Cell, Option<u32>)>,
    folds: BTreeMap<Cell, Fold>,
    alarms: BTreeSet<Cell>,
}

#[derive(PartialEq)]
enum Fold {
    Local,
    Transfer,
}

impl Deployments {
    pub(crate) fn alarm(&mut self, at: Cell) {
        self.alarms.insert(at);
    }

    pub(crate) fn urgent(&self, at: Cell) -> bool {
        self.alarms.contains(&at)
    }

    /// One yard has one fold action. A local alarm or an unsafe exit can
    /// reserve it without authorizing an expansion. Current turn only.
    fn claim(&mut self, at: Cell, why: Fold) -> bool {
        if let std::collections::btree_map::Entry::Vacant(slot) = self.folds.entry(at) {
            slot.insert(why);
            true
        } else {
            false
        }
    }

    pub(crate) fn claim_fold(&mut self, at: Cell) -> bool {
        self.claim(at, Fold::Local)
    }

    pub(crate) fn request_transfer(&mut self, at: Cell) -> bool {
        self.claim(at, Fold::Transfer)
    }

    pub(crate) fn fold_reserved(&self, at: Cell) -> bool {
        self.folds.contains_key(&at)
    }

    pub(crate) fn departing(&self, at: Cell) -> bool {
        self.folds.get(&at) == Some(&Fold::Transfer)
    }

    pub(crate) fn reserve(&mut self, id: Actor, at: Cell) {
        self.sites.entry(id).or_insert((at, None));
    }

    pub(crate) fn blocks(&self, at: Cell, squared_radius: i32) -> bool {
        self.sites.values().any(|(p, _)| p.d(at) <= squared_radius)
    }

    pub(crate) fn reserved(&self, id: Actor) -> bool {
        self.sites.contains_key(&id)
    }

    pub(crate) fn turning(&self, id: Actor) -> bool {
        self.age(id).is_some()
    }

    fn age(&self, id: Actor) -> Option<u32> {
        self.sites.get(&id)?.1
    }
}

pub fn origin(at: Cell, shape: (i32, i32)) -> Cell {
    let step = i32::from(shape.0 > 2 || shape.1 > 2);
    Cell(at.0 - step, at.1 - step)
}
pub(crate) fn covers(o: Cell, shape: (i32, i32), p: Cell) -> bool {
    (0..shape.0).contains(&(p.0 - o.0)) && (0..shape.1).contains(&(p.1 - o.1))
}

pub fn shape(turn: &Turn, yard: &str) -> (i32, i32) {
    if turn.book.known(yard) {
        turn.book.get(yard, "building", 0, None).footprint
    } else {
        (4, 4)
    }
}

/// Choose an offered exit from a real footprint. The caller owns the
/// decision to release this unit and any additional lane reservations.
pub(crate) fn vacate<'a>(
    turn: &Turn<'_, 'a>,
    other: Object,
    start: Cell,
    shape: (i32, i32),
    allowed: impl Fn(Cell) -> bool,
) -> Option<&'a serde_json::Value> {
    turn.w
        .actions(other)
        .filter(|a| a["kind"] == "move")
        .filter_map(|a| Some((Cell::at(a)?, a)))
        .filter(|(p, _)| {
            !covers(start, shape, *p) && !turn.intel.knowledge.avoid(other.pos, *p) && allowed(*p)
        })
        .min_by_key(|(p, _)| other.pos.d(*p))
        .map(|(_, action)| action)
}

pub(crate) fn clearing<'a>(
    turn: &Turn<'_, 'a>,
    u: Object,
    shape: (i32, i32),
    tasks: &mut Activity,
    orders: &mut Plan<'a>,
) -> bool {
    let start = origin(u.pos, shape);
    let mut found = false;
    for &other in &turn.w.units {
        if other.id == u.id || !covers(start, shape, other.pos) || turn.book.profile(other).air {
            continue;
        }
        found = true;
        let id = turn.ids.id(other);
        if tasks.occupied.contains(&id) || turn.book.yard_for(other.code).is_some() {
            continue;
        }
        if let Some(a) = vacate(turn, other, start, shape, |_| true) {
            tasks.occupied.insert(id);
            orders.push((245, Intent::Offered(a)));
            tasks.events.push("yard_clear");
        }
    }
    found
}

impl Construction {
    pub fn observe(&mut self, turn: &Turn, tasks: &mut Activity) {
        let w = turn.w;
        self.duck.observe(turn, tasks);
        // UnderConstruction also covers the reverse animation after sale.
        // Only a dispatch on a previously finished building or a current
        // Selling observation can identify it as a departure.
        let exits = std::mem::take(&mut self.exits);
        let leaving = w
            .bases
            .iter()
            .filter(|b| {
                b.hp != Some(0)
                    && (b.raw["mission"] == "Selling"
                        || exits.get(&b.pos).is_some_and(|exit| {
                            b.code == exit.code
                                && w.tick.checked_sub(exit.tick) == Some(1)
                                && w.frame
                                    .checked_sub(exit.frame)
                                    .is_some_and(|dt| (1..=64).contains(&dt))
                                && !w.actions(**b).any(|v| v["kind"] == exit.kind)
                        }))
            })
            .map(|b| b.pos)
            .collect();
        tasks.deploying.departures = crate::extension::Departures::read(turn, leaving);
        self.pending.retain(|&actor, pending| {
            if w.bases
                .iter()
                .any(|b| b.code == pending.code && b.pos == pending.origin)
            {
                tasks.verified += 1;
                tasks.events.push("yard_observed");
                return false;
            }
            if let Some(age) = w.frame.checked_sub(pending.frame)
                && age <= TURNING
                && let Some(u) = turn.ids.get(actor)
                && turn.book.yard_for(u.code) == Some(pending.code.as_str())
                && pending.origin == origin(u.pos, shape(turn, &pending.code))
            {
                if age < TURNING {
                    tasks.deploying.sites.insert(actor, (u.pos, Some(age)));
                }
                return true;
            }
            tasks.interrupted += 1;
            tasks.events.push("yard_unconfirmed");
            false
        });
        self.stepped.retain(|&actor, f| {
            turn.ids.get(actor).is_some() && w.frame.checked_sub(*f).is_some_and(|age| age < 96)
        });
    }

    pub fn plan<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, orders: &mut Plan<'a>) {
        let w = turn.w;
        self.duck.plan(turn, tasks, orders);
        let first = w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) == 0;
        for (&actor, &u) in &turn.ids.units {
            let Some(yard) = turn.book.yard_for(u.code) else {
                continue;
            };
            let shape = shape(turn, yard);
            let waiting = tasks.deploying.age(actor).is_some_and(|age| age < 48);
            // Transfers and their escorts are owned by the investment planner.
            if tasks.occupied.contains(&actor) {
                self.duck.release(actor);
                continue;
            }
            // Hiding only vetoes this planner's deployment. Leave the
            // vehicle and the unused foundation free for emergency orders.
            if !waiting && self.duck.waits(turn, actor, u) {
                tasks.events.push("yard_hides");
                continue;
            }
            tasks.occupied.insert(actor);
            let deploy = w.actions(u).find(|a| a["kind"] == "deploy");
            // An undeployed, unassigned vehicle can gain building space
            // even on land with no deposits. Never delay an emergency
            // redeployment or change an accepted journey.
            if !waiting
                && deploy.is_some()
                && (!first || w.frame == 0)
                && !self.stepped.contains_key(&actor)
                && turn.policy.knobs.on("site-plan")
                && turn.map.growth_slots(origin(u.pos, shape), shape, |q| {
                    w.bases.iter().any(|b| b.pos.d(q) <= 5)
                }) <= 1
                && !turn
                    .intel
                    .targets
                    .iter()
                    .any(|e| e.enemy && e.center().d(u.pos) <= 16 * 16)
                && let Some(step) = turn.map.deploy_move(w, u, shape)
                && let Some(p) = Cell::at(step)
                && p.d(u.pos) <= 16
                && turn.map.visible(p)
                && turn.map.buildable(w, origin(p, shape), shape)
                && !turn.intel.knowledge.avoid(u.pos, p)
                && turn.map.growth_slots(origin(p, shape), shape, |q| {
                    w.bases.iter().any(|b| b.pos.d(q) <= 5)
                }) >= 3
            {
                orders.push((248, Intent::Offered(step)));
                tasks.events.push("yard_room");
                continue;
            }
            if waiting || deploy.is_some() {
                tasks.deploying.reserve(actor, u.pos);
            }
            if first && w.frame <= 48 && (waiting || deploy.is_some()) {
                // Issuing group movement now can drive the starting escort into
                // the foundation before the vehicle has finished turning.
                for (&id, &friend) in &turn.ids.units {
                    if u.pos.d(friend.pos) <= 64
                        && turn.book.yard_for(friend.code).is_none()
                        && !turn.book.profile(friend).engineer
                        && !turn.book.profile(friend).air
                    {
                        tasks.occupied.insert(id);
                    }
                }
                tasks.events.push("yard_perimeter");
            }
            if waiting {
                continue;
            }
            let unsafe_site = !first
                && u.pos.d(w.home) > 144
                && turn.intel.targets.iter().any(|t| {
                    t.enemy
                        && t.danger > 0
                        && t.center().d(u.pos) < (t.stats.primary.range / 256 + 3).max(6).pow(2)
                });
            if unsafe_site && u.can("march") && w.view["exploredTerrain"].is_array() {
                if !self.stepped.contains_key(&actor) {
                    orders.push((246, Intent::Route(u, w.home, false)));
                    tasks.events.push("yard_evacuate");
                }
            } else if let Some(a) = deploy {
                orders.push((255, Intent::Offered(a)));
                tasks.events.push(if first {
                    "yard_deploy"
                } else {
                    "additional_yard"
                });
            } else if !self.stepped.contains_key(&actor) {
                // Try to free a physically occupied site before moving the MCV.
                if clearing(turn, u, shape, tasks, orders) && w.frame % 128 < 80 {
                    continue;
                }
                if let Some(a) = turn.map.deploy_move(w, u, shape) {
                    orders.push((248, Intent::Offered(a)));
                    tasks.events.push("yard_reposition");
                }
            }
        }
    }

    pub fn submitted(&mut self, turn: &Turn, orders: &Dispatch, sent: &[String]) {
        self.duck.submitted(turn, orders, sent);
        let w = turn.w;
        // Include every planner, even an emergency sale. Neither the actor's
        // temporary alias nor a proposed fold can be carried into the next view.
        self.exits.clear();
        for &b in &w.bases {
            if !valid(b.code) || b.hp == Some(0) || b.raw["underConstruction"] == true {
                continue;
            }
            for action in w.actions(b) {
                let kind = match text(action, "kind") {
                    "sell" => "sell",
                    "undeploy" => "undeploy",
                    _ => continue,
                };
                if sent.iter().any(|id| action["id"] == *id) {
                    self.exits.insert(
                        b.pos,
                        Exit {
                            code: b.code.to_owned(),
                            kind,
                            tick: w.tick,
                            frame: w.frame,
                        },
                    );
                    break;
                }
            }
        }
        for (&actor, &cmd) in orders {
            let Some(u) = turn.ids.get(actor) else {
                continue;
            };
            let Some(yard) = turn.book.yard_for(u.code) else {
                continue;
            };
            match cmd {
                Issued::Deploy => {
                    self.pending.insert(
                        actor,
                        Attempt {
                            origin: origin(u.pos, shape(turn, yard)),
                            code: yard.into(),
                            frame: w.frame,
                        },
                    );
                }
                Issued::Move(_) | Issued::March(..) => {
                    self.stepped.insert(actor, w.frame);
                }
                _ => {}
            }
        }
    }
}
