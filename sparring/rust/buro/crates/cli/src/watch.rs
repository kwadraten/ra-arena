//! Guard vulnerable assets from the current seat's observations. Hidden contacts
//! only restrict movement. Disappearance never awards a kill or an enemy alias.
use crate::{
    combat::{Activity, Turn, combatant},
    economy::*,
    execute::{Intent, Plan},
    rules::{Kind, Role as UnitRole, Stats},
    strategic::{Target, point, price},
    world::*,
};
use buro_search::SCALE;
use buro_tasks::Actor;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

mod network;
mod rear;
mod sentries;
pub use rear::rear_needs;
#[derive(Default)]
pub struct Watch {
    rear: rear::Rear,
    protected: Option<(u32, Actor)>,
    retained: Vec<(u32, Actor)>,
    guards: BTreeMap<Actor, Post>,
    blocked: BTreeMap<(Actor, Cell), u32>,
    frame: Option<u32>,
    pending: Vec<Pending>,
    attempts: Vec<Attempt>,
    spent: BTreeMap<Cell, u32>,
}
#[derive(Clone)]
struct Post {
    code: String,
    waypoint: Cell,
    progress: u32,
    best: i32,
    goal: Cell,
    asset: Cell,
    since: u32,
    on_station: bool,
    // Being close to the asset does not tell us whether AreaGuard was issued.
    guard_sent: bool,
}
struct Pending {
    key: String,
    role: Role,
}
enum Role {
    Watch(Actor, Post),
    Guard(Actor),
    Interdict(Attempt),
    Probe(Cell),
}
struct Attempt {
    asset: Cell,
    code: String,
    intruder: String,
    owner: String,
    started: u32,
}

fn vulnerable(own: Stats, intruder: Stats) -> bool {
    intruder.engineer && own.capturable
        || intruder.spy && own.spyable
        || intruder.demolition && own.critical
}
fn alarm_value(turn: &Turn, b: Object) -> i32 {
    let s = turn.book.profile(b);
    let value = price(s);
    value
        + match turn.book.kind(b.code) {
            Kind::ConYard => 4000,
            Kind::Factory | Kind::Lab => 2800,
            Kind::Barracks => 2200,
            Kind::Refinery => 1800 + turn.w.cash.unwrap_or(0).clamp(0, 6000) / 2,
            Kind::Oil => 2400,
            _ if TECH.contains(&b.code) => 1500,
            _ if s.power > 0 && s.power > turn.w.surplus.unwrap_or(0) => 2000,
            _ => 400,
        }
}
pub(crate) fn threat<'a>(turn: &Turn<'_, 'a>, t: Target<'a>) -> Option<(i32, Object<'a>)> {
    if !t.enemy || !(t.stats.engineer || t.stats.spy || t.stats.demolition) {
        return None;
    }
    turn.w
        .bases
        .iter()
        .copied()
        .filter_map(|b| {
            let s = turn.book.profile(b);
            if !vulnerable(s, t.stats) {
                return None;
            }
            let d = b.pos.d(t.center()).isqrt();
            if d > 15 {
                return None;
            }
            let edge = (d - s.footprint.0.max(s.footprint.1) / 2).max(0);
            let eta = edge * SCALE / t.stats.speed.max(1);
            let urgency = alarm_value(turn, b) + 8000 / (edge + 1) + (256 - eta).max(0) * 8;
            Some((urgency, b))
        })
        .max_by_key(|v| v.0)
}
fn vantage(
    turn: &Turn,
    b: Object,
    dog: Object,
    covered: &BTreeSet<Cell>,
    alarm: bool,
) -> Option<Cell> {
    let goal = turn
        .intel
        .knowledge
        .provenance
        .alert
        .filter(|w| w.site == b.pos)
        .map_or_else(
            || turn.map.atlas.opposite.unwrap_or(turn.w.rally),
            |w| w.approach,
        );
    let (width, height) = turn.book.profile(b).footprint;
    let (width, height) = (width.clamp(1, 6), height.clamp(1, 6));
    let shared = if alarm {
        vec![]
    } else {
        sentries::overlap(turn, b, dog, covered, goal)
    };
    let ring = if shared.is_empty() { 1 } else { 3 };
    let door = Cell(
        goal.0.clamp(b.pos.0, b.pos.0 + width - 1),
        goal.1.clamp(b.pos.1, b.pos.1 + height - 1),
    );
    let reach = (turn.book.profile(dog).secondary.range / SCALE).clamp(0, 10);
    let perimeter = (-ring..width + ring).flat_map(|x| {
        (-ring..height + ring).filter_map(move |y| {
            (x < 0 || x >= width || y < 0 || y >= height).then_some(Cell(b.pos.0 + x, b.pos.1 + y))
        })
    });
    perimeter
        .filter(|&p| {
            turn.map.walk(p)
                && turn.map.atlas.inside(p)
                && turn.map.visible(p)
                && !turn.w.bases.iter().any(|&other| {
                    let (dx, dy) = turn.book.profile(other).footprint;
                    (0..dx.clamp(1, 12)).contains(&(p.0 - other.pos.0))
                        && (0..dy.clamp(1, 12)).contains(&(p.1 - other.pos.1))
                })
                && !turn
                    .w
                    .units
                    .iter()
                    .any(|o| turn.book.has_role(o.code, UnitRole::Miner) && o.pos.d(p) <= 2)
                && !turn.intel.knowledge.hazards.iter().any(|h| h.contains(p))
        })
        .min_by_key(|&p| {
            let front = p.d(goal) + p.d(b.pos) * 4;
            let dx = (p.0 - b.pos.0).clamp(0, width - 1);
            let dy = (p.1 - b.pos.1).clamp(0, height - 1);
            let gap = p.d(Cell(b.pos.0 + dx, b.pos.1 + dy));
            let bonus = shared
                .iter()
                .map(|&(entry, risk)| {
                    // The slower of the two responses limits this shared post.
                    let slack = reach.pow(2) - p.d(entry).max(p.d(door));
                    if slack < 0 {
                        0
                    } else {
                        risk * (slack + 1) / (reach.pow(2) + 1)
                    }
                })
                .sum::<i32>();
            (Reverse(bonus), gap > 2, front)
        })
}

const WATCH_PRIORITY: u8 = 152;

/// Only visible hostile specialists influence this score. A standing watch
/// or replacing a missing guard is justified by our own exposed assets.
pub fn sentry_priority(t: &Turn, grid: crate::blackout::Grid) -> Option<u8> {
    let w = t.w;
    let cash = w.cash?;
    if w.count_codes(t.book.codes_of_kind(Kind::Barracks)) == 0
        || w.bases.len() > 256
        || w.units.len() > 512
        || t.intel.targets.len() > 256
    {
        return None;
    }
    let emergency = t.intel.targets.iter().any(|&e| threat(t, e).is_some())
        || t.intel
            .knowledge
            .provenance
            .alert
            .is_some_and(|w| w.score >= 2200);
    let home = w.bases.iter().copied().any(|o| {
        let s = t.book.profile(o);
        (s.power > 0 || rear::production(t, o)) && s.spyable && o.hp.is_some_and(|hp| hp > 0)
    });
    if !emergency
        && (!home || w.frame < 3000 || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0)
    {
        return None;
    }
    let dogs = w
        .units
        .iter()
        .filter(|&&u| SCOUT.contains(&u.code) && t.book.profile(u).detector);
    let exposed_factory = w.frame >= 4000
        && cash >= 700
        && w.bases.iter().any(|&b| {
            rear::production(t, b)
                && t.book.profile(b).spyable
                && !dogs.clone().any(|u| u.pos.d(b.pos) <= 36)
        });
    let staff = dogs.clone().count();
    let vacancy = sentries::vacancy(t, staff, emergency);
    if !vacancy
        && (staff >= 2
            || !emergency
                && !exposed_factory
                && dogs.clone().any(|u| {
                    w.bases
                        .iter()
                        .any(|&b| t.book.profile(b).power > 0 && b.pos.d(u.pos) <= 100)
                }))
    {
        return None;
    }
    if list(w.view, "production")
        .iter()
        .any(|p| SCOUT.contains(&text(p, "type")))
    {
        return None;
    }
    let available = SCOUT.iter().any(|&code| {
        let s = t.book.get(code, "infantry", 0, None);
        s.detector
            && s.cost_known
            && s.price > 0
            && cash
                >= s.price.saturating_add(if emergency {
                    0
                } else if grid.unexplained {
                    100
                } else {
                    300
                })
            && w.offers
                .iter()
                .any(|o| o["kind"] == "produce" && o["type"] == code)
    });
    available.then_some(if emergency {
        239
    } else if grid.unexplained {
        233
    } else {
        222
    })
}

impl Watch {
    /// When a factory or lab is exposed, keep one of two local detectors
    /// home. This is insurance based solely on our own production assets.
    fn insurance(t: &Turn) -> Option<Cell> {
        if t.w.frame < 960
            || (t.w.frame >= 3600 && !sentries::late(t))
            || !t.w.view["exploredTerrain"].is_array()
        {
            return None;
        }
        let b =
            t.w.bases
                .iter()
                .copied()
                .filter(|&b| {
                    matches!(t.book.kind(b.code), Kind::Factory | Kind::Lab)
                        && t.book.profile(b).spyable
                        && b.pos.d(t.w.home) <= 400
                })
                .max_by_key(|b| (alarm_value(t, *b), b.pos))?;
        (t.w.units
            .iter()
            .filter(|&&u| {
                SCOUT.contains(&u.code)
                    && u.hp != Some(0)
                    && u.can("march")
                    && t.book.profile(u).detector
            })
            .take(2)
            .count()
            == 2)
            .then_some(b.pos)
    }

    /// A visible last-mile threat takes precedence over borrowing both dogs
    /// for a distant capture. Only reserve a free local detector for this tick.
    pub fn protect_posts(&mut self, t: &Turn, a: &mut Activity) {
        if self.protected.is_some_and(|(f, _)| f == t.w.frame)
            || self.retained.first().is_some_and(|(f, _)| *f == t.w.frame)
        {
            return;
        }
        self.protected = None;
        self.retained.clear();
        if t.w.units.len() > 512 || t.w.bases.len() > 256 || t.intel.targets.len() > 256 {
            return;
        }
        if sentries::late(t)
            && self
                .frame
                .is_some_and(|f| f < t.w.frame && t.w.frame - f <= 64)
        {
            // A live watch post may be borrowed once a threat is seen. Retain it
            // across the earlier carrier/escort pass, even on otherwise quiet ticks.
            for (&id, p) in &self.guards {
                if !a.riders.contains_key(&id)
                    && t.ids.get(id).is_some_and(|u| {
                        u.hp != Some(0) && u.can("march") && t.book.profile(u).detector
                    })
                    && t.w
                        .bases
                        .iter()
                        .any(|b| b.pos == p.asset && b.code == p.code)
                    && a.occupied.insert(id)
                {
                    self.retained.push((t.w.frame, id));
                }
            }
            if !self.retained.is_empty() {
                a.events.push("rear_hold_posts");
            }
        }
        let danger = t
            .intel
            .targets
            .iter()
            .copied()
            .filter_map(|x| {
                threat(t, x)
                    .or_else(|| {
                        rear::near_site(t, x).filter(|(_, b)| self.rear.landing_risk(t, x, b.pos))
                    })
                    .filter(|(_, b)| b.pos.d(x.center()) <= 144)
                    .map(|(v, b)| (x.stats.engineer, v, b.pos, x))
            })
            .max_by_key(|&(engineer, v, p, _)| (engineer, v, p));
        let threat_at = danger.map(|(_, _, p, _)| p);
        let Some(asset) = threat_at
            .or_else(|| t.intel.knowledge.provenance.alert.map(|w| w.site))
            .or_else(|| sentries::treasury(t))
            .or_else(|| Self::insurance(t))
        else {
            return;
        };
        // The escort pass runs before interdict. Hold only current,
        // in-range responders and return them to watch on the same tick.
        let has_sentry = self
            .retained
            .iter()
            .any(|&(_, id)| t.ids.get(id).is_some_and(|u| u.pos.d(asset) <= 144));
        if let Some((_, _, _, x)) = danger
            && (x.stats.engineer || x.stats.spy || t.book.facts(x.object.code).is_crew_carrier)
        {
            for target in std::iter::once(x).chain(rear::screens(t, asset)) {
                if let Some((id, _)) = rear::local_shot(t, a, target) {
                    a.occupied.insert(id);
                    self.retained.push((t.w.frame, id));
                }
            }
        }
        if has_sentry {
            return;
        }
        if let Some((_, id)) = t
            .ids
            .units
            .iter()
            .filter_map(|(&id, &u)| {
                let d = u.pos.d(asset);
                (d <= 144
                    && SCOUT.contains(&u.code)
                    && u.hp != Some(0)
                    && !a.riders.contains_key(&id)
                    && !a.occupied.contains(&id)
                    && u.can("march")
                    && t.book.profile(u).detector)
                    .then_some((d, id))
            })
            .min()
        {
            a.occupied.insert(id);
            self.protected = Some((t.w.frame, id));
            a.events.push(if threat_at.is_some() {
                "rear_keep_sentry"
            } else {
                "rear_production_sentry"
            });
        }
    }

    /// Reconcile the exact current-tick destination after navigation and
    /// screening. A different actor, priority or attack route cannot confirm it.
    pub fn routed(&mut self, t: &Turn, plan: &Plan) {
        for action in &mut self.pending {
            let Role::Watch(id, ref mut post) = action.role else {
                continue;
            };
            action.key.clear();
            let Some(u) = t.ids.get(id) else {
                continue;
            };
            for &(priority, intent) in plan {
                if priority == WATCH_PRIORITY
                    && let Intent::Route(o, p, false) = intent
                    && o.id == u.id
                {
                    post.waypoint = p;
                    post.best = u.pos.d(p);
                    action.key = format!("r:{}:march:{}:{}:{}", t.w.tick, u.id, p.0, p.1);
                    break;
                }
            }
        }
    }

    fn update(&mut self, turn: &Turn, a: &mut Activity) {
        let w = turn.w;
        self.pending.clear();
        self.spent.retain(|_, until| *until > w.frame);
        self.attempts.retain(|m| {
            let protected = w.bases.iter().any(|b| b.pos == m.asset && b.code == m.code);
            let age = w.frame.saturating_sub(m.started);
            if !protected {
                a.events.push("asset_lost_contact");
                a.interrupted += 1;
                return false;
            }
            if age >= 160 {
                if m.intruder != "SPY"
                    && turn.map.visible(m.asset)
                    && !turn.intel.targets.iter().any(|t| {
                        t.enemy
                            && t.object.code == m.intruder
                            && text(t.object.raw, "owner") == m.owner
                            && t.center().d(m.asset) <= 100
                    })
                {
                    a.events.push("asset_retained_observed");
                    a.verified += 1;
                } else {
                    a.events.push("intercept_unresolved");
                }
                return false;
            }
            true
        });
        self.blocked.retain(|_, until| *until > w.frame);
        self.guards.retain(|id, p| {
            let Some(u) = turn.ids.get(*id) else {
                a.interrupted += 1;
                a.events.push("guard_missing");
                return false;
            };
            if !w.bases.iter().any(|o| o.pos == p.asset && o.code == p.code)
                || a.occupied.contains(id)
                || a.riders.contains_key(id)
                || !u.can("march")
                || !turn.book.profile(u).detector
                || turn.intel.knowledge.avoid(u.pos, p.goal)
            {
                a.interrupted += 1;
                return false;
            }
            let gap = u.pos.d(p.goal);
            if gap <= 2 && !p.on_station {
                p.on_station = true;
                p.since = w.frame;
                a.verified += 1;
                a.events.push("guard_arrived");
            }
            if p.on_station {
                // Area guard leaves the post to intercept automatically. Reissuing a
                // march at the three-cell boundary cancels that interception.
                // Retain only a short, local excursion by an armed patrol.
                if gap <= 2 {
                    p.progress = w.frame;
                }
                let pursuing = turn.policy.knobs.on("counterespionage")
                    && p.guard_sent
                    && gap > 9
                    && gap <= 64
                    && w.frame.saturating_sub(p.progress) <= 160;
                if pursuing {
                    a.events.push("guard_sortie");
                    return true;
                }
                if gap > 9
                    || w.frame.saturating_sub(p.since)
                        >= if sentries::late(turn) { 1280 } else { 640 }
                {
                    a.events.push("guard_released");
                    return false;
                }
                return true;
            }
            let waypoint_gap = u.pos.d(p.waypoint);
            if waypoint_gap < p.best {
                p.best = waypoint_gap;
                p.progress = w.frame;
            }
            if w.frame.saturating_sub(p.progress) >= 112 || w.frame.saturating_sub(p.since) >= 1024
            {
                self.blocked
                    .insert((*id, p.asset), w.frame.saturating_add(192));
                a.events.push("guard_blocked");
                a.interrupted += 1;
                return false;
            }
            true
        });
    }
    pub fn plan<'a>(&mut self, turn: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        for (f, id) in self.retained.drain(..) {
            if f == turn.w.frame {
                a.occupied.remove(&id);
            }
        }
        if let Some((f, id)) = self.protected.take()
            && f == turn.w.frame
        {
            a.occupied.remove(&id);
        }
        if self
            .frame
            .is_some_and(|last| turn.w.frame < last || turn.w.frame - last > 64)
        {
            *self = Self::default();
        }
        self.frame = Some(turn.w.frame);
        self.update(turn, a);
        let w = turn.w;
        if w.units.len() > 512 || w.bases.len() > 256 || turn.intel.targets.len() > 256 {
            return;
        }
        let mut alarms = turn
            .intel
            .targets
            .iter()
            .filter_map(|&t| threat(turn, t).map(|(v, b)| (v, b, t)))
            .collect::<Vec<_>>();
        alarms.sort_by_key(|(v, b, _)| (Reverse(*v), b.pos));
        alarms.truncate(6);
        for (index, &(_, b, t)) in alarms.iter().enumerate() {
            a.opportunities += 1;
            a.rear_alarm.get_or_insert(b.pos);
            let mut defenders = turn
                .ids
                .units
                .iter()
                .filter_map(|(&id, &u)| {
                    if a.occupied.contains(&id)
                        || a.riders.contains_key(&id)
                        || !combatant(turn.book, u.code)
                        || u.pos.d(t.center()) > 324
                    {
                        return None;
                    }
                    let s = turn.book.profile(u);
                    let h = s.hit(&t.stats);
                    let contact = s.detector && u.category == "infantry";
                    if u.hp == Some(0) {
                        return None;
                    }
                    if h.damage == 0 && !contact && !s.can_control(&t.stats) {
                        return None;
                    }
                    let order = crate::tower::direct(w, u, t)?;
                    let d = point(u.pos).distance(point(t.center()));
                    let eta = (d - h.range.max(s.primary.range)).max(0) / s.speed.max(1);
                    if eta > 150
                        || !s.air && eta > 0 && turn.intel.knowledge.avoid(u.pos, t.center())
                    {
                        return None;
                    }
                    let time = if contact || h.damage >= t.stats.hp(t.object) {
                        0
                    } else {
                        h.reload.min(120)
                    };
                    let local = u.pos.d(t.center()) <= 64 && eta <= 48;
                    // Leave a specialist for the next intruder if a different
                    // local defender can already stop this one. An extra shot
                    // on a spy must not leave the yard without any responder.
                    let shared = alarms[index + 1..].iter().any(|&(_, _, other)| {
                        u.pos.d(other.center()) <= 324
                            && crate::tower::direct(w, u, other).is_some()
                    });
                    Some((
                        (eta + time, !contact, price(s), id),
                        id,
                        order,
                        local,
                        shared,
                    ))
                })
                .collect::<Vec<_>>();
            let alternative = defenders.iter().any(|q| q.3 && !q.4);
            defenders.sort_unstable_by_key(|q| (alternative && q.4, q.0));
            // Direct evidence of a nearby C4 unit outweighs the possibility
            // of additional cargo. Allow one extra local responder. An
            // adjacent sentry may join both shooters in a point-blank breach.
            let breach = t.stats.spy
                && turn.policy.knobs.on("counterespionage")
                && (b.pos.d(t.center()) <= 9
                    || b.pos.d(t.center()) <= 36 && defenders.iter().any(|q| q.3 && !q.0.1));
            let capture = t.stats.engineer && b.pos.d(t.center()) <= 36;
            let urgent = t.stats.demolition && b.pos.d(t.center()) <= 49 || breach || capture;
            let extra = urgent
                && t.stats.demolition
                && b.pos.d(t.center()) <= 25
                && defenders.iter().any(|(_, id, _, local, _)| {
                    *local
                        && turn
                            .ids
                            .get(*id)
                            .is_some_and(|u| SCOUT.contains(&u.code) && u.pos.d(t.center()) <= 20)
                });
            for (index, (_, id, order, _, _)) in defenders
                .into_iter()
                .enumerate()
                .filter(|(i, q)| *i == 0 || urgent && q.3 && !q.4)
                .take(2 + usize::from(extra))
            {
                // A point-blank capture can justify a second shot. Keep
                // the local responder covering a dog or parasite available.
                if capture
                    && index > 0
                    && rear::screens(turn, b.pos).any(|x| {
                        rear::local_shot(turn, a, x).is_some_and(|(shooter, _)| shooter == id)
                    })
                {
                    continue;
                }
                self.guards.remove(&id);
                a.occupied.insert(id);
                let key = text(order, "id").to_owned();
                self.pending.push(Pending {
                    key,
                    role: Role::Interdict(Attempt {
                        asset: b.pos,
                        code: b.code.to_owned(),
                        intruder: t.object.code.to_owned(),
                        owner: text(t.object.raw, "owner").to_owned(),
                        started: w.frame,
                    }),
                });
                a.events.push(if index != 0 {
                    "rear_ground_backup"
                } else if t.stats.spy {
                    "spy_intercept"
                } else if t.stats.engineer {
                    "engineer_intercept"
                } else {
                    "demolition_intercept"
                });
                out.push((248, Intent::Offered(order)));
            }
        }
        self.rear.plan(turn, a, out);
        if a.rear_alarm.is_none()
            && let Some(approach) = turn.intel.knowledge.provenance.alert
        {
            a.rear_alarm = Some(approach.site);
            a.events.push("watch_approach");
        }
        if let Some(asset) = a.rear_alarm
            && !self.guards.values().any(|p| p.asset.d(asset) <= 16)
            && let Some((&id, _)) = self
                .guards
                .iter()
                .filter(|(id, p)| {
                    !a.occupied.contains(id)
                        && p.asset != asset
                        && !self.blocked.contains_key(&(**id, asset))
                })
                .filter_map(|(id, _)| Some((id, turn.ids.get(*id)?.pos.d(asset))))
                .filter(|(_, d)| *d <= 196)
                .min_by_key(|(_, d)| *d)
        {
            self.guards.remove(&id);
            a.events.push("guard_reassigned");
        }
        for (&id, post) in &mut self.guards {
            if !a.occupied.insert(id) {
                // Another task just pre-empted this dog. Re-arm if it returns.
                post.guard_sent = false;
                continue;
            }
            if post.on_station
                && !post.guard_sent
                && let Some(u) = turn.ids.get(id)
                && u.can("guard")
            {
                self.pending.push(Pending {
                    key: format!("r:{}:guard:{}", w.tick, u.id),
                    role: Role::Guard(id),
                });
                out.push((WATCH_PRIORITY, Intent::Stance(u, "guard")));
                a.events.push("guard_stance");
            }
            if !post.on_station
                && post.waypoint != post.goal
                && let Some(u) = turn.ids.get(id)
                && u.pos.d(post.waypoint) <= 2
            {
                let mut next = post.clone();
                next.waypoint = post.goal;
                next.best = u.pos.d(post.goal);
                self.pending.push(Pending {
                    key: format!(
                        "r:{}:march:{}:{}:{}",
                        w.tick, u.id, post.goal.0, post.goal.1
                    ),
                    role: Role::Watch(id, next),
                });
                out.push((WATCH_PRIORITY, Intent::Route(u, post.goal, false)));
                a.events.push("guard_continue");
            }
        }
        self.counterfire(turn, a, out);
        let treasury = sentries::treasury(turn);
        let insurance = treasury.or_else(|| Self::insurance(turn));
        if a.rear_alarm.is_none() && insurance.is_none() && (w.frame % 96 >= 16 || w.frame < 1500)
            || w.bases.len() > 256
            || w.units.len() > 512
            || !w.view["exploredTerrain"].is_array()
        {
            return;
        }
        // Nobody guards against spies while the rival is not even found.
        if a.rear_alarm.is_none()
            && treasury.is_none()
            && crate::fronts::hunting(turn)
            && w.frame < 6_000
        {
            return;
        }
        let staff = turn
            .ids
            .units
            .values()
            .filter(|&&u| SCOUT.contains(&u.code) && turn.book.profile(u).detector)
            .count();
        let cap = staff
            .saturating_sub(usize::from(
                w.frame < 3000 && a.rear_alarm.is_none() && treasury.is_none(),
            ))
            .min(3);
        if self.guards.len() >= cap {
            return;
        }
        let mut covered = self
            .guards
            .values()
            .map(|p| p.asset)
            .collect::<BTreeSet<_>>();
        let mut remaining = cap - self.guards.len();
        if treasury.is_some() && a.rear_alarm.is_none() {
            remaining = remaining.min(1usize.saturating_sub(self.guards.len()));
        }
        let mut available = turn
            .ids
            .units
            .iter()
            .filter(|&(_, u)| SCOUT.contains(&u.code))
            .collect::<Vec<_>>();
        available.sort_by_key(|&(&id, u)| (u.pos.d(w.home), id));
        let mut network = network::Network::read(turn, &self.guards, a.rear_alarm.is_some());
        for (&id, &u) in available.into_iter().take(8) {
            let s = turn.book.profile(u);
            if remaining == 0 {
                break;
            }
            if a.occupied.contains(&id)
                || a.riders.contains_key(&id)
                || !s.detector
                || !u.can("march")
                || !SCOUT.contains(&u.code)
            {
                continue;
            }
            let mut assets = w
                .bases
                .iter()
                .copied()
                .filter(|&b| {
                    let st = turn.book.profile(b);
                    (st.capturable || st.spyable || (a.rear_alarm == Some(b.pos) && st.critical))
                        && !self.blocked.contains_key(&(id, b.pos))
                        && !covered.iter().any(|p| p.d(b.pos) <= 16)
                        && !turn.intel.knowledge.avoid(u.pos, b.pos)
                        && u.pos.d(b.pos) <= 1225
                })
                .collect::<Vec<_>>();
            assets.sort_by_cached_key(|b| {
                // A building's sensor range is a weighting signal only. No proof of detection.
                let built = w.bases.iter().any(|&anchor| {
                    let detector = turn.book.profile(anchor);
                    detector.detector
                        && detector.detect_range > 0
                        && anchor.pos.d(b.pos) < detector.detect_range.pow(2)
                        && w.surplus.is_some_and(|s| s >= 0)
                });
                // A spyable generator can disable the entire grid. Keep the
                // first standing detector near one, even under nominal surplus.
                let s = turn.book.profile(*b);
                let home_power = s.power > 0
                    && s.spyable
                    && b.pos.d(w.home) <= 400
                    && !covered.iter().any(|p| {
                        w.bases
                            .iter()
                            .any(|&b| b.pos == *p && turn.book.profile(b).power > 0)
                    });
                (
                    Reverse(a.rear_alarm == Some(b.pos)),
                    Reverse(treasury == Some(b.pos)),
                    Reverse(sentries::priority(turn, *b, built, &covered)),
                    Reverse(insurance == Some(b.pos) && staff == 2),
                    Reverse(home_power),
                    Reverse(rear::production(turn, *b) && s.spyable),
                    Reverse(
                        alarm_value(turn, *b)
                            .saturating_sub(u.pos.d(b.pos) * 2)
                            .saturating_sub(if built { 500 } else { 0 }),
                    ),
                    b.pos,
                )
            });
            if let Some((b, p, reallocated)) =
                network.select(turn, u, assets, &covered, a.rear_alarm.is_some())
            {
                network.book(turn, u, p);
                if reallocated {
                    a.events.push("guard_network");
                }
                a.opportunities += 1;
                a.occupied.insert(id);
                remaining -= 1;
                covered.insert(b.pos);
                let stationed = u.pos.d(p) <= 2;
                let post = Post {
                    goal: p,
                    asset: b.pos,
                    code: b.code.to_owned(),
                    since: w.frame,
                    on_station: stationed,
                    guard_sent: false,
                    waypoint: p,
                    best: u.pos.d(p),
                    progress: w.frame,
                };
                if stationed {
                    self.guards.insert(id, post);
                    if u.can("guard") {
                        self.pending.push(Pending {
                            key: format!("r:{}:guard:{}", w.tick, u.id),
                            role: Role::Guard(id),
                        });
                        out.push((WATCH_PRIORITY, Intent::Stance(u, "guard")));
                    }
                    a.events.push("guard_at_post");
                } else {
                    self.pending.push(Pending {
                        key: format!("r:{}:march:{}:{}:{}", w.tick, u.id, p.0, p.1),
                        role: Role::Watch(id, post),
                    });
                    a.events.push("guard_selected");
                    out.push((WATCH_PRIORITY, Intent::Route(u, p, false)));
                }
            }
        }
    }
    fn counterfire<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = turn.w;
        // Work from actual public cell offers, even when no enemy is visible.
        // The same legal and safety gates apply to a gun and a parked vehicle.
        if !turn
            .intel
            .knowledge
            .contacts
            .iter()
            .any(|c| c.quality < 100 && w.frame.saturating_sub(c.seen) <= 96)
        {
            return;
        }
        for (&id, &u) in &turn.ids.units {
            if tasks.occupied.contains(&id)
                || u.category != "vehicle"
                || !combatant(turn.book, u.code)
                || u.hp.unwrap_or(0) < 65
            {
                continue;
            }
            let s = turn.book.profile(u);
            if s.air || s.explodes {
                continue;
            }
            for order in w
                .actions(u)
                .filter(|o| o["kind"] == "force_attack" && text(o, "target").is_empty())
            {
                let Some(p) = Cell::at(order) else { continue };
                if self.spent.contains_key(&p) || tasks.static_cells.contains(&p) {
                    continue;
                }
                let dist = point(u.pos).distance(point(p));
                if !(s.primary.min..=s.primary.range).contains(&dist) {
                    continue;
                }
                let Some(enemy) = crate::tower::lost_target(turn, p) else {
                    continue;
                };
                if !crate::tower::clear_shot(turn, s, p, &enemy) {
                    continue;
                }
                tasks.occupied.insert(id);
                tasks.opportunities += 1;
                tasks.events.push("recent_contact_cell_fire");
                self.pending.push(Pending {
                    key: text(order, "id").to_owned(),
                    role: Role::Probe(p),
                });
                out.push((183, Intent::Offered(order)));
                return;
            }
        }
    }
    pub fn submitted(&mut self, w: &World, orders: &[String]) {
        for action in self.pending.drain(..) {
            if action.key.is_empty() {
                if let Role::Watch(k, ref post) = action.role {
                    self.guards.remove(&k);
                    self.blocked
                        .insert((k, post.asset), w.frame.saturating_add(96));
                }
                continue;
            }
            if !orders.contains(&action.key) {
                continue;
            }
            match action.role {
                Role::Watch(k, p) => {
                    self.guards.insert(k, p);
                }
                Role::Guard(k) => {
                    if let Some(post) = self.guards.get_mut(&k) {
                        post.guard_sent = true;
                    }
                }
                Role::Interdict(m) => {
                    if !self.attempts.iter().any(|x| {
                        x.asset == m.asset && x.intruder == m.intruder && x.owner == m.owner
                    }) {
                        self.attempts.push(m);
                    }
                }
                Role::Probe(p) => {
                    self.spent.insert(p, w.frame.saturating_add(320));
                }
            }
        }
    }
}

// Screen approach orders from all modules, including engine pursuit caused by a
// distant attack. Existing in-range fire and moves out of the risk circle survive.
pub fn screen<'a>(turn: &Turn<'_, 'a>, tasks: &mut Activity, orders: &mut Plan<'a>) {
    let k = &turn.intel.knowledge;
    let fields = &tasks.radiation;
    if k.hazards.is_empty() && fields.is_empty() {
        return;
    }
    let crosses = |from: Cell, to: Cell| fields.iter().any(|h| h.blocks(from, to));
    orders.retain(|(_, intent)| {
        let (u, to, fire) = match intent {
            Intent::Route(u, p, _) => (*u, *p, false),
            Intent::Interact(u, "move_target" | "board", target) => (*u, target.pos, false),
            Intent::Interact(u, "attack_move_target", target) if !fields.is_empty() => {
                (*u, target.pos, true)
            }
            Intent::Offered(a)
                if matches!(
                    text(a, "kind"),
                    "move"
                        | "attack"
                        | "attack_move"
                        | "capture"
                        | "infiltrate"
                        | "board"
                        | "harvest"
                ) =>
            {
                let Some(&u) = turn.w.units.iter().find(|u| u.id == text(a, "unit")) else {
                    return true;
                };
                let code = text(a, "target");
                let Some(dest) = turn
                    .w
                    .targets
                    .get(code)
                    .or_else(|| turn.w.units.iter().find(|t| t.id == code))
                    .map(|o| o.pos)
                    .or_else(|| Cell::at(a))
                else {
                    return true;
                };
                (u, dest, a["kind"] == "attack")
            }
            _ => return true,
        };
        let stats = turn.book.profile(u);
        if stats.air || fire && point(u.pos).distance(point(to)) <= stats.primary.range {
            return true;
        }
        // A raid can accept an ambush. It cannot clear friendly radiation.
        if !stats.rad_immune() && crosses(u.pos, to) {
            tasks.events.push("radiation_approach_blocked");
            return false;
        }
        let daring = |id| turn.ids.get(id).is_some_and(|d| d.id == u.id);
        if !k.avoid(u.pos, to) || tasks.daring.iter().any(|&id| daring(id)) {
            return true;
        }
        // Do not sacrifice infantry, support, harvesters or a fragile scout to force a reveal.
        if u.category == "infantry"
            || turn.book.has_role(u.code, UnitRole::Miner)
            || SCOUT.contains(&u.code)
            || stats.primary.range == 0
            || k.hazards.iter().any(|h| !h.visible && h.blocks(u.pos, to))
        {
            tasks.events.push("ambush_approach_blocked");
            return false;
        }
        true
    });
    if fields.is_empty() {
        return;
    }
    // Dropping a new route does not cancel a previous march or pursuit. A safe
    // replacement, including an outward step, always outranks this brake.
    let pursuit = |u: Object| {
        let key = text(u.raw, "target");
        if u.raw["moving"] == true
            && u.raw["mission"] == "Attack"
            && u.raw["targetInRange"] == false
            && turn.w.enemy(key)
        {
            turn.w.targets.get(key).map(|target| target.pos)
        } else {
            None
        }
    };
    for &u in &turn.w.units {
        if u.category == "infantry"
            && let Some(p) = u.destination().or_else(|| pursuit(u))
            && crosses(u.pos, p)
            && u.can("stop")
        {
            let s = turn.book.profile(u);
            if !s.air && !s.rad_immune() {
                orders.push((0, Intent::Stance(u, "stop")));
            }
        }
    }
}

#[cfg(test)]
mod tests;
