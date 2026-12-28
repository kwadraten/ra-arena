//! Owned MCVs may be delivered, captured or collected. A submitted deploy
//! reserves the footprint until the vehicle is replaced by the expected yard.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::Kind,
    world::*,
};
use ares_tasks::Actor;
use std::collections::BTreeMap;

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
    stepped: BTreeMap<Actor, u32>,
    duck: crate::duck::Duck,
}

struct Attempt {
    origin: Cell,
    code: String,
    frame: u32,
}

pub fn origin(at: Cell, shape: (i32, i32)) -> Cell {
    let step = i32::from(shape.0 > 2 || shape.1 > 2);
    Cell(at.0 - step, at.1 - step)
}
fn covers(o: Cell, shape: (i32, i32), p: Cell) -> bool {
    (0..shape.0).contains(&(p.0 - o.0)) && (0..shape.1).contains(&(p.1 - o.1))
}

pub fn shape(turn: &Turn, yard: &str) -> (i32, i32) {
    if turn.book.known(yard) {
        turn.book.get(yard, "building", 0, None).footprint
    } else {
        (4, 4)
    }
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
        let order = turn
            .w
            .actions(other)
            .filter(|a| a["kind"] == "move")
            .filter_map(|a| Some((Cell::at(a)?, a)))
            .filter(|(p, _)| {
                !covers(start, shape, *p) && !turn.intel.knowledge.avoid(other.pos, *p)
            })
            .min_by_key(|(p, _)| other.pos.d(*p));
        if let Some((_, a)) = order {
            tasks.occupied.insert(id);
            orders.push((245, Intent::Offered(a)));
            tasks.events.push("yard_clear");
        }
    }
    found
}

impl Construction {
    pub fn plan<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, orders: &mut Plan<'a>) {
        let w = turn.w;
        self.pending.retain(|&actor, pending| {
            if w.bases
                .iter()
                .any(|b| b.code == pending.code && b.pos == pending.origin)
            {
                tasks.verified += 1;
                tasks.events.push("yard_observed");
                return false;
            }
            if w.frame.saturating_sub(pending.frame) > 96 || turn.ids.get(actor).is_none() {
                tasks.interrupted += 1;
                tasks.events.push("yard_unconfirmed");
                return false;
            }
            true
        });
        self.stepped
            .retain(|&actor, f| turn.ids.get(actor).is_some() && w.frame.saturating_sub(*f) < 96);
        self.duck.plan(turn, tasks, orders);
        let first = w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) == 0;
        for (&actor, &u) in &turn.ids.units {
            let Some(yard) = turn.book.yard_for(u.code) else {
                continue;
            };
            let shape = shape(turn, yard);
            let waiting = self.pending.get(&actor).is_some_and(|attempt| {
                w.frame.saturating_sub(attempt.frame) < 48 && attempt.origin == origin(u.pos, shape)
            });
            // Transfers and their escorts are owned by the investment planner.
            if !tasks.occupied.insert(actor) {
                continue;
            }
            let deploy = w.actions(u).find(|a| a["kind"] == "deploy");
            if waiting || deploy.is_some() {
                tasks.deploying.push(u.pos);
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
            if self.duck.waits(turn, u) {
                tasks.events.push("yard_hides");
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

    pub fn submitted(&mut self, turn: &Turn, orders: &[String]) {
        let w = turn.w;
        for (&actor, &u) in &turn.ids.units {
            let Some(yard) = turn.book.yard_for(u.code) else {
                continue;
            };
            if let Some(a) = w.actions(u).find(|a| orders.iter().any(|s| a["id"] == *s)) {
                if a["kind"] == "deploy" {
                    self.pending.insert(
                        actor,
                        Attempt {
                            origin: origin(u.pos, shape(turn, yard)),
                            code: yard.into(),
                            frame: w.frame,
                        },
                    );
                } else if a["kind"] == "move" {
                    self.stepped.insert(actor, w.frame);
                }
            } else if orders
                .iter()
                .any(|s| s.starts_with("r:") && s.split(':').nth(3) == Some(u.id))
            {
                self.stepped.insert(actor, w.frame);
            }
        }
    }
}
