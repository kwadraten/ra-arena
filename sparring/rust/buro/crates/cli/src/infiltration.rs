//! Commit one spy to an existing assault or a separate economic raid.
//! Cover troops keep their own assignments. Only current offers can enter buildings.
mod grid;
mod returns;
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    memory::Hazard,
    rules::{Kind, Role as UnitRole},
    strategic::{Target, point},
    world::{Cell, Object, list, text},
};
use buro_tasks::Actor;
pub(crate) use returns::Gains;
use std::collections::BTreeMap;

const SCREEN: &[&str] = &["E1", "E2", "GGI", "FLAKT", "YURI", "INIT"];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Benefit {
    Cash,
    Power,
    Tech,
    Vehicles,
    Infantry,
}
fn benefit(t: &Turn, x: Target) -> Option<Benefit> {
    let s = x.stats;
    let c = x.object.code;
    if !x.enemy
        || x.object.category != "building"
        || !t.book.known(c)
        || !s.spyable
        || x.object.hp == Some(0)
    {
        return None;
    }
    classify(t, c, s)
}

/// A carrier may approach a useful spy target, but only the spy can enter.
pub(crate) fn safe_destination(t: &Turn, from: Cell, x: Target) -> bool {
    benefit(t, x).is_some() && !blocked(t, from, x.center())
}

fn classify(t: &Turn, c: &str, s: crate::rules::Stats) -> Option<Benefit> {
    if !s.spy_site() || !t.book.known(c) {
        return None;
    }
    let kind = t.book.kind(c);
    if kind == Kind::Power && s.power > 0 && t.book.spy_blackout > 0 {
        Some(Benefit::Power)
    } else if kind == Kind::Lab {
        Some(Benefit::Tech)
    } else if kind == Kind::Refinery && s.storage > 0 && t.book.spy_percent > 0 {
        Some(Benefit::Cash)
    } else if kind == Kind::Factory && s.factory == "vehicle" {
        Some(Benefit::Vehicles)
    } else if kind == Kind::Barracks && s.factory == "infantry" {
        Some(Benefit::Infantry)
    } else {
        None
    }
}

fn screen(u: Object) -> bool {
    u.category == "infantry" && SCREEN.contains(&u.code) && u.hp.is_some_and(|h| h >= 40)
}

// A nearby specialist counts only after its own planner committed a relevant attack.
fn supporting(t: &Turn, u: Object, target: Object) -> bool {
    u.pos.d(target.pos) <= 49
        && (target.category == "infantry" && crate::knowledge::SCOUT_CODES.contains(&u.code)
            || target.category == "vehicle" && u.code == crate::knowledge::DRONE_CODE
            || matches!(target.category, "infantry" | "vehicle")
                && t.book.facts(u.code).is_crew_carrier
                && t.book.profile(u).primary.base > 0)
}

/// A lone spy and one moving with a screen use the same visible disguise options.
pub(crate) fn disguise<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    owner: &str,
) -> Option<(&'a serde_json::Value, Object<'a>)> {
    let w = t.w;
    w.actions(u)
        .filter(|o| o["kind"] == "disguise")
        .filter_map(|o| {
            let target = *w.targets.get(text(o, "target"))?;
            (w.enemy(target.id)
                && (target.category == "infantry"
                    || target.category.is_empty()
                        && t.book.entry_by_offer()
                        && SCREEN.contains(&target.code))
                && !t.book.has_role(target.code, UnitRole::Spy)
                && !t.book.profile(target).detector)
                .then_some((o, target))
        })
        .min_by_key(|(_, o)| {
            (
                text(o.raw, "owner") != owner,
                !SCREEN.contains(&o.code),
                o.pos.d(u.pos),
            )
        })
}

fn open_door(t: &Turn, u: Object, x: Target) -> bool {
    let s = t.book.profile(u);
    u.pos.d(x.center()) <= 36
        && t.w
            .actions(u)
            .any(|o| o["kind"] == "infiltrate" && o["target"] == x.object.id)
        && !t.intel.targets.iter().filter(|e| e.enemy).any(|e| {
            let h = e.stats.hit(&s);
            h.damage > 0
                && [u.pos, x.center()]
                    .into_iter()
                    .any(|p| point(e.center()).distance(point(p)) <= h.range)
        })
}

/// Quote the same legal, fresh destination for a courier and a spy on
/// foot. Detector paths are tested separately at each actual approach.
pub(crate) fn quote(t: &Turn, x: Target) -> Option<i32> {
    let kind = benefit(t, x)?;
    if t.policy.gains.redundant(t, kind, x.object.code) || blocked(t, x.center(), x.center()) {
        return None;
    }
    Some(utility(
        t,
        kind,
        text(x.object.raw, "owner"),
        x.center(),
        0,
        false,
    ))
}

/// A minimal observation has no rule catalogue. A live action addressed
/// to this spy can still establish a destination on foot. Do not turn it
/// into an opportunity to produce a spy, book a car or infer a reward.
pub(crate) fn walk_in(t: &Turn, u: Object, x: Target) -> Option<i32> {
    if !t.book.entry_by_offer() {
        return quote(t, x);
    }
    if !x.enemy
        || !x.stats.spyable
        || x.object.category != "building"
        || x.object.hp == Some(0)
        || blocked(t, u.pos, x.center())
        || !t
            .w
            .actions(u)
            .any(|a| a["kind"] == "infiltrate" && a["target"] == x.object.id)
    {
        return None;
    }
    use crate::knowledge::{TargetValue, target_value};
    let prior = match t.book.kind(x.object.code) {
        Kind::Refinery if t.w.cash.is_some_and(|cash| cash < 2200) => {
            TargetValue::SpyRefineryLowCash
        }
        Kind::Refinery => TargetValue::SpyRefineryHighCash,
        Kind::Barracks | Kind::Factory | Kind::Lab => TargetValue::SpyProducerBonus,
        Kind::Power if t.intel.directive.attack() => TargetValue::SpyPowerAttackBonus,
        _ => return None,
    };
    Some(target_value(prior))
}

pub(crate) fn available<'a>(t: &Turn<'_, 'a>) -> Option<(&'a str, i32)> {
    let w = t.w;
    if w.units.len() > 512
        || t.intel.targets.len() > 256
        || w.bases.len() > 256
        || w.count_codes(t.book.codes_of_role(UnitRole::Spy)) > 0
        || list(w.view, "production")
            .iter()
            .any(|x| t.book.has_role(text(x, "type"), UnitRole::Spy))
    {
        return None;
    }
    w.offers
        .iter()
        .filter_map(|x| {
            let code = text(x, "type");
            if x["kind"] != "produce" || !t.book.has_role(code, UnitRole::Spy) {
                return None;
            }
            let s = t.book.get(code, "infantry", 0, None);
            (s.spy && s.cost_known && s.price > 0).then_some((code, s.price))
        })
        .min_by_key(|&(c, price)| (price, c))
}

pub fn needs(t: &Turn) -> Vec<(u8, String)> {
    let w = t.w;
    let Some((code, price)) = available(t) else {
        return vec![];
    };
    if crate::raiders::besieged(t) {
        return vec![];
    }
    if t.policy.raid.spy.is_some() && w.cash.unwrap_or(0) >= price.saturating_add(900) {
        return vec![(236, code.to_owned())];
    }
    let covered = w
        .units
        .iter()
        .copied()
        .filter(|&u| screen(u))
        .take(3)
        .count()
        >= 3;
    if !covered
        || w.cash.unwrap_or(0) < price.saturating_add(1200)
        || !t
            .intel
            .targets
            .iter()
            .any(|&x| quote(t, x).is_some_and(|v| v >= price))
    {
        return vec![];
    }
    vec![(225, code.to_owned())]
}

pub(crate) fn blocked(t: &Turn, from: Cell, to: Cell) -> bool {
    t.intel.knowledge.avoid(from, to)
        || t.intel
            .knowledge
            .hidden_detectors
            .iter()
            .any(|h| h.contains(to) || h.blocks(from, to))
        || t.intel.targets.iter().any(|q| {
            if !q.enemy || !q.stats.detector {
                return false;
            }
            // A safety margin for moving detectors, not an inferred engine radius.
            let zone = Hazard {
                center: q.center(),
                reach: q.stats.detect_range.max(4).saturating_add(2),
                age: 0,
                visible: true,
            };
            zone.contains(to) || zone.blocks(from, to)
        })
}
#[derive(Clone, PartialEq, Eq)]
struct Site {
    code: String,
    pos: Cell,
    owner: String,
}
impl Site {
    fn from(o: Object) -> Self {
        Self {
            code: o.code.to_owned(),
            pos: o.pos,
            owner: text(o.raw, "owner").to_owned(),
        }
    }
    fn matches(&self, o: Object) -> bool {
        self.pos == o.pos && self.code == o.code && self.owner == text(o.raw, "owner")
    }
}

struct Mask {
    code: String,
    owner: String,
    at: u32,
}
struct Run {
    id: Actor,
    since: u32,
    mask: Option<Mask>,
    site: Site,
    progress: u32,
    best: i32,
    sent: Option<u32>,
    last_cash: Option<i32>,
    last_pos: Cell,
}
enum Action {
    Mask(Mask),
    Enter,
    Join,
}
#[derive(Default)]
pub struct CellTeam {
    run: Option<Run>,
    evidence: returns::Evidence,
    // Short lease for the disembarked actor. A budget loss is retriable
    // without a second unload or an escort appearing at the door.
    landing: Option<(Actor, u32)>,
    pending: Option<(String, Action)>,
    last: Option<u32>,
    cooldown: u32,
    fighting: BTreeMap<Actor, u32>,
    unloading: BTreeMap<Actor, (u32, i32)>,
    screen_contact: Option<(Cell, u32)>,
}

fn utility(t: &Turn, kind: Benefit, owner: &str, pos: Cell, close: usize, remote: bool) -> i32 {
    let w = t.w;
    match kind {
        Benefit::Cash => {
            let activity = t.intel.knowledge.enemies.get(owner).map_or(0, |e| {
                // Production and cash flow are evidence of an active
                // economy. The opponent's bank balance remains hidden.
                if e.income900 <= 0 && e.factories == 0 && e.workers == 0 {
                    -400
                } else {
                    (e.income900.clamp(0, 1600) / 4) as i32
                        + if e.crowd >= 12 || e.recruits.is_some_and(|n| n >= 5) {
                            300
                        } else {
                            0
                        }
                }
            });
            ((if w.cash.unwrap_or(i32::MAX) < 1600 {
                2600
            } else {
                1300
            }) + activity)
                * t.book.spy_percent.clamp(1, 100)
                / 50
        }
        Benefit::Power => {
            let affected = t.intel.targets.iter().any(|b| {
                b.enemy
                    && text(b.object.raw, "owner") == owner
                    && b.stats.powered
                    && b.stats.power < 0
                    && b.center().d(pos) <= 400
            });
            (if remote || affected && close >= 2 {
                3200
            } else {
                850
            }) * t.book.spy_blackout.min(1000) as i32
                / 1000
        }
        Benefit::Tech => {
            if w.count_codes(t.book.codes_of_kind(Kind::Barracks)) > 0
                && w.cash.unwrap_or(0) >= 1600
            {
                2200
            } else {
                950
            }
        }
        Benefit::Vehicles => {
            if w.count_codes(t.book.codes_of_kind(Kind::Factory)) > 0 {
                1950 + if list(w.view, "production")
                    .iter()
                    .any(|v| v["category"] == "vehicle")
                {
                    475
                } else {
                    0
                }
            } else {
                600
            }
        }
        Benefit::Infantry => {
            if w.count_codes(t.book.codes_of_kind(Kind::Barracks)) > 0 {
                1550 + if list(w.view, "production").iter().any(|v| {
                    v["category"] == "infantry" && !t.book.has_role(text(v, "type"), UnitRole::Spy)
                }) {
                    800
                } else {
                    0
                }
            } else {
                500
            }
        }
    }
}

impl CellTeam {
    fn end(&mut self, now: u32, a: &mut Activity, reason: &'static str) {
        self.run = None;
        self.cooldown = now.saturating_add(144);
        a.interrupted += 1;
        a.events.push(reason);
    }

    fn sync(&mut self, now: u32) {
        if self.last.is_some_and(|f| now < f || now - f > 32) {
            *self = Self::default();
        }
        self.last = Some(now);
        self.landing = self.landing.filter(|&(_, until)| now <= until);
    }
    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        let w = t.w;
        let now = w.frame;
        self.sync(now);
        self.pending = None;
        self.fighting.retain(|_, until| now <= *until);
        self.unloading
            .retain(|_, (at, _)| now.saturating_sub(*at) <= 96);
        if w.units.len() > 512 || t.intel.targets.len() > 256 {
            return;
        }
        self.covered(t, a, out);
    }
    pub fn diagnostic(&self) -> Option<serde_json::Value> {
        None
    }
    pub fn resting(&self, t: &Turn) -> bool {
        self.run.is_some() || self.landing.is_some() || t.w.frame < self.cooldown
    }

    // An accepted unload and a smaller manifest allow a partial drop.
    // Never carry passenger aliases across observations.
    fn arrived(&self, t: &Turn, id: Actor, spy: Object) -> bool {
        !t.ids.previous.contains_key(&id)
            && self.unloading.iter().any(|(&car, &(_, count))| {
                let Some(v) = t.ids.get(car) else {
                    return false;
                };
                v.pos.d(spy.pos) <= 25
                    && v.occupants().is_some_and(|n| n < count)
                    && t.book.profile(v).may_board(&t.book.profile(spy))
                    && !t.ids.units.iter().any(|(&other, u)| {
                        other != id
                            && u.pos.d(v.pos) <= 25
                            && t.book.has_role(u.code, UnitRole::Spy)
                    })
            })
    }

    fn covered<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        let w = t.w;
        let now = w.frame;
        if let Some((id, _)) = a.spy_entry {
            self.landing = Some((id, now.saturating_add(128)));
        }
        let selected = if let Some(r) = &self.run {
            let Some(u) = t
                .ids
                .get(r.id)
                .filter(|u| t.book.has_role(u.code, UnitRole::Spy))
            else {
                // Even a plausible cash increase could be passive income, a crate or a sale.
                let near = r.sent.is_some() && r.last_pos.d(r.site.pos) <= 25;
                if near
                    && matches!((r.last_cash,w.cash),(Some(old),Some(new)) if new.saturating_sub(old)>=500)
                    && t.book.kind(&r.site.code) == Kind::Refinery
                {
                    a.events.push("cell_cash_coincidence");
                }
                self.end(
                    now,
                    a,
                    if near {
                        "cell_entry_unconfirmed"
                    } else {
                        "cell_missing"
                    },
                );
                return;
            };
            if a.occupied.contains(&r.id) || a.riders.contains_key(&r.id) {
                self.end(now, a, "cell_preempted");
                return;
            }
            Some((r.id, u))
        } else {
            t.ids
                .units
                .iter()
                .filter(|(id, u)| {
                    t.book.has_role(u.code, UnitRole::Spy)
                        && !a.occupied.contains(id)
                        && !a.riders.contains_key(id)
                })
                .min_by_key(|&(&id, _)| (self.landing.is_none_or(|(k, _)| k != id), id))
                .map(|(&id, &u)| (id, u))
        };
        let Some((id, u)) = selected else {
            return;
        };
        if !t.book.known(u.code) || !t.book.profile(u).spy {
            return;
        }
        let guards = t
            .ids
            .units
            .iter()
            .filter(|(k, v)| {
                v.pos.d(u.pos) <= 100
                    && !a.riders.contains_key(k)
                    && (screen(**v)
                        || self.fighting.contains_key(k) && v.hp.is_some_and(|h| h >= 40))
            })
            .map(|(&k, &v)| (k, v))
            .collect::<Vec<_>>();
        // A defender leaving sight can also end the visible contact that
        // justified the original distraction. Reuse that opportunity briefly,
        // not the defender's identity or an assumed kill.
        if guards.len() >= 2
            && t.intel.targets.iter().any(|q| {
                q.enemy
                    && q.object.category == "infantry"
                    && guards.iter().any(|(_, v)| v.pos.d(q.center()) <= 49)
            })
        {
            self.screen_contact = Some((u.pos, now));
        }
        if self.arrived(t, id, u) {
            self.landing = Some((id, now.saturating_add(128)));
        }
        let landed = self.landing.is_some_and(|(k, _)| k == id);
        if landed {
            a.occupied.insert(id);
        }
        if self.run.is_none() {
            if now < self.cooldown && !landed {
                if guards.len() >= 2
                    && t.intel.targets.iter().any(|x| {
                        benefit(t, *x).is_some()
                            && x.center().d(u.pos) <= 225
                            && blocked(t, u.pos, x.center())
                    })
                {
                    a.occupied.insert(id);
                }
                return;
            }
            if guards.len() < 2 && !landed || u.hp.unwrap_or(0) < 50 {
                return;
            }
            let grid = grid::Windows::read(t);
            let speed = t.book.profile(u).speed.max(1);
            let best = t
                .intel
                .targets
                .iter()
                .copied()
                .filter_map(|x| {
                    let kind = benefit(t, x)?;
                    let goal = x.center();
                    let gap = u.pos.d(goal);
                    if gap > 1600
                        || t.policy.gains.redundant(t, kind, x.object.code)
                        || a.assault_sites.contains(&goal) && a.spy_entry != Some((id, goal))
                        || blocked(t, u.pos, goal)
                    {
                        return None;
                    }
                    let forward = guards
                        .iter()
                        .filter(|(k, g)| {
                            g.pos.d(goal) < gap
                                || self.fighting.contains_key(k)
                                || g.pos.d(goal) <= 144
                        })
                        .count();
                    let entry = landed && open_door(t, u, x);
                    if forward < 2 && !entry {
                        return None;
                    }
                    let close = guards.iter().filter(|(_, g)| g.pos.d(goal) <= 225).count();
                    let owner = text(x.object.raw, "owner");
                    let eta = gap.isqrt() * buro_search::SCALE / speed;
                    let remote = grid.remote(kind, owner, goal, eta);
                    let value = utility(t, kind, owner, goal, close, remote) - gap / 2;
                    (value > 0).then_some((value, x, kind, remote, entry))
                })
                .max_by_key(|(v, x, _, _, entry)| (*entry, *v, x.center()));
            let Some((_, x, kind, remote, _)) = best else {
                // Do not hand the same blocked offer to the fallback while a
                // local group is facing a detector. No command is fabricated.
                if t.intel.targets.iter().any(|x| {
                    benefit(t, *x).is_some()
                        && x.center().d(u.pos) <= 225
                        && blocked(t, u.pos, x.center())
                        && w.actions(u)
                            .any(|o| o["kind"] == "infiltrate" && o["target"] == x.object.id)
                }) {
                    a.occupied.insert(id);
                    a.events.push("cell_wait_detector");
                }
                return;
            };
            if remote {
                a.events.push("cell_remote_power");
            }
            self.run = Some(Run {
                id,
                since: now,
                mask: None,
                site: Site::from(x.object),
                progress: now,
                best: u.pos.d(x.center()),
                sent: None,
                last_cash: w.cash,
                last_pos: u.pos,
            });
            a.opportunities += 1;
            a.events.push(match kind {
                Benefit::Cash => "cell_cash",
                Benefit::Power => "cell_power",
                Benefit::Tech => "cell_tech",
                Benefit::Vehicles => "cell_vehicles",
                Benefit::Infantry => "cell_infantry",
            });
        }
        let Some(r) = self.run.as_mut() else {
            return;
        };
        let dest = r.site.pos;
        let target = t
            .intel
            .targets
            .iter()
            .find(|x| r.site.matches(x.object) && benefit(t, **x).is_some());
        let gap = u.pos.d(dest);
        if gap < r.best {
            r.progress = now;
            r.best = gap;
        }
        r.last_pos = u.pos;
        r.last_cash = w.cash;
        if target.is_none()
            || a.assault_sites.contains(&dest) && a.spy_entry != Some((id, dest))
            || target.is_some_and(|x| {
                benefit(t, *x).is_some_and(|b| t.policy.gains.redundant(t, b, x.object.code))
            })
            || blocked(t, u.pos, dest)
            || u.hp.unwrap_or(0) < 35
            || now - r.since > 768
            || now - r.progress > 144
        {
            a.occupied.insert(id);
            if u.can("stop") {
                out.push((239, Intent::Stance(u, "stop")));
            }
            self.end(
                now,
                a,
                if target.is_none() {
                    "cell_target_lost"
                } else {
                    "cell_break"
                },
            );
            return;
        }
        let live = target.unwrap();
        let clear = open_door(t, u, *live);
        let door = landed && clear;
        let target = live.object;
        a.occupied.insert(id);
        if gap <= 144 {
            a.assault_sites.insert(dest);
        }
        if r.sent.is_some_and(|f| now - f < 160) {
            return;
        }
        if landed && !clear && guards.len() < 2 {
            a.events.push("cell_wait_door");
            return;
        }
        if !door && guards.len() < 2 && !(r.sent.is_some() && clear) {
            if u.can("stop") {
                out.push((239, Intent::Stance(u, "stop")));
            }
            self.end(now, a, "cell_screen_lost");
            return;
        }
        if let Some(m) = &r.mask {
            if now - m.at < 16 {
                return;
            }
            let same = t.intel.targets.iter().any(|e| {
                e.enemy
                    && e.object.code == m.code
                    && text(e.object.raw, "owner") == m.owner
                    && w.actions(u)
                        .any(|o| o["kind"] == "disguise" && o["target"] == e.object.id)
            });
            if same && now - m.at < 48 {
                return;
            }
            if same {
                self.end(now, a, "cell_mask_unconfirmed");
                return;
            }
        }
        if !door
            && r.mask.is_none()
            && let Some((order, model)) = disguise(t, u, &r.site.owner)
        {
            self.pending = Some((
                text(order, "id").to_owned(),
                Action::Mask(Mask {
                    code: model.code.to_owned(),
                    owner: text(model.raw, "owner").to_owned(),
                    at: now,
                }),
            ));
            out.push((237, Intent::Offered(order)));
            a.events.push("cell_disguise");
            return;
        }
        let nearby = guards
            .iter()
            .filter(|(_, v)| v.pos.d(dest) <= 196 && v.pos.d(u.pos) <= 36)
            .count();
        let engaged = guards
            .iter()
            .any(|(k, v)| self.fighting.contains_key(k) && v.pos.d(dest) <= 256);
        let mixed = nearby >= 2
            && (engaged
                || t.intel.targets.iter().any(|q| {
                    q.enemy
                        && q.object.category != "building"
                        && q.center().d(dest) <= 100
                        && guards.iter().any(|(_, v)| v.pos.d(q.center()) <= 49)
                }));
        let recent = nearby >= 2
            && gap <= 36
            && r.mask.is_some()
            && self
                .screen_contact
                .is_some_and(|(p, f)| now - f <= 96 && u.pos.d(p) <= 16);
        let go = door
            || recent
            || (mixed && gap <= 225 && (r.mask.is_some() || gap <= 36))
            || (r.sent.is_some() && clear);
        if go
            && let Some(o) = w
                .actions(u)
                .find(|o| o["kind"] == "infiltrate" && o["target"] == target.id)
        {
            self.pending = Some((text(o, "id").to_owned(), Action::Enter));
            out.push((239, Intent::Offered(o)));
            if door {
                a.events.push("cell_unload_entry");
            }
            a.events.push("cell_infiltrate");
            return;
        }
        // Follow a legal, visible empty flank beside existing infantry, never send the infantry.
        if !u.can("march") || gap <= 36 || now % 48 >= 16 {
            return;
        }
        if let Some(p) = guards
            .iter()
            .flat_map(|(_, v)| {
                [(0, 1), (0, -1), (-1, 0), (1, 0)].map(|(x, y)| Cell(v.pos.0 + x, v.pos.1 + y))
            })
            .filter(|&p| {
                p.d(dest) < gap
                    && p.d(u.pos) > 1
                    && t.map.atlas.inside(p)
                    && t.map.visible(p)
                    && t.map.walk(p)
                    && !w.units.iter().chain(&w.bases).any(|v| v.pos == p)
                    && !blocked(t, u.pos, p)
            })
            .min_by_key(|&p| p.d(u.pos) + p.d(dest))
        {
            out.push((171, Intent::Route(u, p, false)));
            self.pending = Some((
                format!("r:{}:march:{}:{}:{}", w.tick, u.id, p.0, p.1),
                Action::Join,
            ));
            a.events.push("cell_follow");
        }
    }

    pub fn submitted(&mut self, t: &Turn, orders: &[String], dispatch: &crate::execute::Dispatch) {
        if !t.policy.knobs.on("specials")
            || !t.policy.knobs.on("infiltration")
            || t.w.units.len() > 512
        {
            return;
        }
        self.evidence.sent(t, orders);
        for (&id, cmd) in dispatch {
            if !matches!(
                cmd,
                crate::execute::Issued::Other | crate::execute::Issued::Fire(_)
            ) {
                continue;
            }
            let Some(u) = t.ids.get(id) else { continue };
            let Some(o) =
                t.w.actions(u)
                    .find(|o| orders.iter().any(|k| k == text(o, "id")))
            else {
                continue;
            };
            if o["kind"] == "unload"
                && let Some(n) = u.occupants().filter(|&n| n > 0)
            {
                self.unloading.insert(id, (t.w.frame, n));
            } else if o["kind"] == "attack"
                && let Some(e) = t.intel.by_id(text(o, "target")).filter(|e| e.enemy)
                && (screen(u) || supporting(t, u, e.object))
            {
                let window = if screen(u) { 16 } else { 64 };
                self.fighting.insert(id, t.w.frame.saturating_add(window));
            }
        }
        if let Some((key, action)) = self.pending.take()
            && orders.contains(&key)
            && let Some(r) = &mut self.run
        {
            match action {
                Action::Mask(mask) => r.mask = Some(mask),
                Action::Enter => r.sent = Some(t.w.frame),
                Action::Join => {}
            }
        }
    }
}
#[cfg(test)]
mod tests;
