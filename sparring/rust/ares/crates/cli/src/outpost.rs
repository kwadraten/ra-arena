//! A new yard is an option to extend, deliver a miner, or protect a district.
//! Production, placement, appearance of the building and the extra miner
//! are independent observations, with a short lease for a confirmed miner.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    investment::Investment,
    rules::{Kind, Role},
    strategic::{point, price},
    world::*,
};
use ares_search::SCALE;
use ares_tasks::Actor;
use std::collections::BTreeSet;
pub(crate) mod battery;
pub(crate) mod fortify;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Outpost {
    prior_miners: Vec<(String, Cell)>,
    last: BTreeSet<(String, Cell)>,
    placements: Vec<(String, Cell, u32)>,
    expecting: Option<(Cell, String, u32)>,
    guard: Option<Miner>,
    issued: Option<(Actor, Cell)>,
}
struct Miner {
    id: Actor,
    code: String,
    home: Cell,
    since: u32,
    last: Option<(u32, Cell)>,
    targets: Vec<Cell>,
    reached: Option<u32>,
}

fn active(t: &Turn) -> bool {
    t.policy.knobs.on("expansion") && t.policy.knobs.on("outpost") && t.policy.knobs.on("economy")
}
pub fn close(t: &Turn, p: Cell) -> bool {
    t.intel.targets.iter().any(|e| {
        e.enemy
            && e.center().d(p) < 225
            && (e.danger > 0
                || e.stats.engineer
                || e.stats.spy
                || e.stats.demolition
                || e.stats.building)
    })
}
fn has_gift(t: &Turn, code: &str) -> bool {
    t.book.free_unit(code).is_some_and(|key| {
        let s = t.book.get(key, "vehicle", 0, None);
        s.crusher() && s.speed > 0 && !s.explodes && t.book.has_role(key, Role::Miner)
    })
}

pub fn requests(t: &Turn, m: &Investment) -> Vec<(u8, String)> {
    let mut r = Vec::new();
    let Some(p) = m.bridgehead().filter(|_| active(t)) else {
        return r;
    };
    let w = t.w;
    let need = close(t, p);
    let exposed = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.center().d(p) <= 225)
        .take(36)
        .collect::<Vec<_>>();
    let danger = exposed
        .iter()
        .any(|e| e.stats.engineer || e.stats.demolition);
    let crushing = m.bridgehead_crush() && !danger;
    let cash = w.cash.unwrap_or(0);
    let viable = |code: &str| {
        let stats = t.book.get(code, "building", 0, None);
        stats.cost_known
            && cash >= stats.price.max(0) * 2 / 3
            && (stats.power >= 0 || w.surplus.is_some_and(|v| v + stats.power >= 0))
            && w.offers
                .iter()
                .any(|x| x["kind"] == "produce" && x["type"] == code)
    };
    if !w
        .bases
        .iter()
        .any(|b| t.book.kind(b.code) == Kind::Refinery && b.pos.d(p) < 225)
        && let Some(code) = t
            .book
            .codes_of_kind(Kind::Refinery)
            .iter()
            .find(|code| viable(code) && (!crushing || has_gift(t, code)))
    {
        let nearby = t.map.atlas.deposits.iter().any(|q| q.d(p) < 256)
            || w.ores.iter().any(|(q, _)| q.d(p) < 169);
        if nearby {
            r.push((if crushing { 249 } else { 239 }, code.to_owned()))
        }
    }
    if need && cash > 300 {
        let mut best = None;
        for q in w.offers.iter().take(256) {
            if q["kind"] != "produce" {
                continue;
            }
            let code = text(q, "type");
            let s = t.book.get(code, "building", 0, None);
            if !s.building || !viable(code) {
                continue;
            }
            let score = exposed
                .iter()
                .map(|e| {
                    let h = s.hit(&e.stats);
                    if h.damage <= 0 || h.range <= 0 || h.reload <= 0 {
                        return 0i64;
                    }
                    let hp = i64::from(e.stats.hp(e.object));
                    let volley = i64::from(h.damage) * i64::from(h.burst.max(1));
                    let useful = volley.min(hp);
                    let weight = if e.stats.engineer || e.stats.demolition {
                        4
                    } else if e.danger > 0 {
                        2
                    } else {
                        1
                    };
                    useful * i64::from((h.range / SCALE).clamp(1, 12)) * weight
                        / i64::from(h.reload)
                })
                .sum::<i64>()
                * 100
                / i64::from(price(s).max(1));
            if score > 0 && best.as_ref().is_none_or(|(v, _)| score > *v) {
                best = Some((score, code.to_owned()))
            }
        }
        if let Some((_, code)) = best {
            r.push((if danger { 249 } else { 241 }, code))
        }
    }
    if need
        && !danger
        && m.bridgehead_ready()
        && cash >= 1400
        && w.bases
            .iter()
            .any(|b| t.book.kind(b.code) == Kind::Refinery && b.pos.d(p) < 225)
        && !w
            .bases
            .iter()
            .any(|b| t.book.kind(b.code) == Kind::Barracks && b.pos.d(p) < 256)
        && let Some(code) = t
            .book
            .codes_of_kind(Kind::Barracks)
            .iter()
            .find(|code| viable(code))
    {
        r.push((232, code.to_owned()))
    }
    r
}
/// Lower placement cost is better. Only currently offered legal placements
/// can reach this function. Keep exits clear and do not claim a remote kill.
pub fn bias(t: &Turn, m: &Investment, code: &str, at: Cell) -> i32 {
    let Some(p) = m.bridgehead().filter(|_| active(t) && m.bridgehead_ready()) else {
        return 0;
    };
    if at.d(p) > 196 {
        return 0;
    }
    if t.book.kind(code) == Kind::Refinery
        && !t
            .w
            .bases
            .iter()
            .any(|b| t.book.kind(b.code) == Kind::Refinery && b.pos.d(p) <= 196)
    {
        if m.bridgehead_crush() && has_gift(t, code) {
            // The engine tries a cell just south of the foundation centre,
            // then searches from its NW corner. Score both exits. A legal
            // placement near an old yard can be too far from this district.
            let (dx, dy) = t.book.get(code, "building", 0, None).footprint;
            let gate = Cell(at.0 + dx / 2, at.1 + dy / 2 + 1);
            let d = t
                .intel
                .targets
                .iter()
                .filter(|e| {
                    e.enemy
                        && e.object.category == "infantry"
                        && e.stats.crushable
                        && e.stats.deployed_crushable
                        && !e.stats.engineer
                        && !e.stats.air
                        && !e.stats.explodes
                        && p.d(e.center()) <= 144
                })
                .map(|e| gate.d(e.center()).max(at.d(e.center())))
                .min();
            let locality = at.d(p);
            let far = (locality - 64).max(0) * 12;
            if let Some(gap) = d {
                return (-3400 + gap.min(128) * 21 + far + locality * 3).min(0);
            }
            return (-1600 + far + locality * 3).min(0);
        }
        if t.map.atlas.deposits.iter().any(|q| q.d(at) <= 169) {
            return -780;
        }
    }
    if matches!(t.book.kind(code), Kind::Barracks | Kind::Factory)
        && close(t, p)
        && !t.w.bases.iter().any(|b| b.code == code && b.pos.d(p) < 196)
    {
        return -350;
    }
    let s = t.book.get(code, "building", 0, None);
    if s.powered && t.w.surplus.is_none_or(|n| n + s.power < 0) {
        return 0;
    }
    let mut covered = 0;
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.center().d(at) <= 256)
        .take(64)
    {
        let h = s.hit(&e.stats);
        let d = point(at).distance(point(e.center()));
        if h.damage > 0 && (h.min..=h.range).contains(&d) {
            covered += if e.stats.demolition || e.stats.engineer {
                1500
            } else if e.stats.building {
                200
            } else {
                300
            };
        }
    }
    -covered.min(2400)
}

fn blocker<'a>(t: &Turn<'_, 'a>, u: Object, home: Cell, crossed: &[Cell]) -> Option<Object<'a>> {
    let s = t.book.profile(u);
    if !s.crusher()
        || s.speed <= 0
        || s.air
        || s.naval
        || !u.can("move_target")
        || num(u.raw, "cargo") != Some(0)
        || u.hp.unwrap_or(0) < 70
        || u.pos.d(home) > 100
    {
        return None;
    }
    let mut count = 0;
    let mut best = None;
    let mut exposure = 0_i64;
    for e in t.intel.targets.iter().filter(|e| e.enemy) {
        let pos = e.center();
        let near = u.pos.d(pos).min(home.d(pos)) <= 144;
        let h = e.stats.hit(&s);
        if h.damage > 0 && point(pos).distance(point(u.pos)) <= h.range.saturating_add(6 * SCALE) {
            let shots = if h.suicide {
                1
            } else {
                1 + 96 / h.reload.max(1)
            };
            exposure += i64::from(h.damage) * i64::from(h.burst.max(1)) * i64::from(shots);
        }
        if !near || e.stats.building && e.danger == 0 {
            continue;
        }
        count += 1;
        if count > 3
            || e.stats.engineer
            || e.stats.demolition
            || e.stats.explodes
            || e.stats.air
            || !s.definitely_crushes(&e.stats)
        {
            return None;
        }
        let d = u.pos.d(pos);
        if !(1..=49).contains(&d)
            || crossed.contains(&pos)
            || pos.d(home) > 100
            || !t.map.can_cross(u.pos, pos)
            || t.intel.knowledge.avoid(u.pos, pos)
        {
            continue;
        }
        let key = (d + pos.d(home) / 3, std::cmp::Reverse(e.danger), pos);
        if best.is_none_or(|(k, _)| key < k) {
            best = Some((key, e.object))
        }
    }
    if exposure * 3 >= i64::from(s.hp(u)) {
        return None;
    }
    best.map(|(_, o)| o)
}

fn resume<'a>(t: &Turn<'_, 'a>, u: Object, home: Cell, a: &mut Activity, out: &mut Plan<'a>) {
    if num(u.raw, "cargo") != Some(0) {
        return;
    }
    let order =
        t.w.actions(u)
            .filter(|v| v["kind"] == "harvest")
            .filter_map(|v| {
                let p = Cell::at(v)?;
                let rich = t.w.ore_at(p)?;
                if p.d(home) > 196 || t.intel.knowledge.avoid(u.pos, p) {
                    return None;
                }
                let distance = u.pos.d(p) + home.d(p);
                Some((distance / if rich { 2 } else { 1 }, v))
            })
            .min_by_key(|(d, _)| *d);
    if let Some((_, v)) = order {
        out.push((216, Intent::Offered(v)));
        a.occupied.insert(t.ids.id(u));
        a.events.push("outpost_return_offer");
    }
}

impl Outpost {
    fn track(&mut self, t: &Turn, here: Option<Cell>, a: &mut Activity) {
        let w = t.w;
        let now = w.frame;
        self.placements.retain(|(code, p, at)| {
            if now.saturating_sub(*at) > 128 || now < *at {
                return false;
            }
            if !w.bases.iter().any(|b| b.pos == *p && b.code == code) {
                return true;
            }
            if here.is_some_and(|q| p.d(q) <= 196) && !self.last.contains(&(code.clone(), *p)) {
                if t.book.kind(code) == Kind::Refinery {
                    a.events.push("outpost_refinery_observed");
                    if has_gift(t, code)
                        && let Some(gift) = t.book.free_unit(code)
                    {
                        self.expecting = Some((*p, gift.into(), now));
                    }
                } else if matches!(t.book.kind(code), Kind::Barracks | Kind::Factory) {
                    a.events.push("outpost_producer_observed");
                } else {
                    a.events.push("outpost_defense_observed");
                }
            }
            false
        });
        self.last = w.bases.iter().map(|b| (b.code.into(), b.pos)).collect();
        let Some((p, code, since)) = &self.expecting else {
            return;
        };
        if now.saturating_sub(*since) > 128
            || now < *since
            || here.is_none_or(|q| q.d(*p) > 196)
            || !w
                .bases
                .iter()
                .any(|b| b.pos == *p && t.book.free_unit(b.code) == Some(code.as_str()))
        {
            self.expecting = None;
            return;
        }
        // New tracks alone are insufficient evidence. Ambiguous spawns and
        // previous miners returning to the dock must not be borrowed.
        let mut found = t.ids.units.iter().filter(|(id, u)| {
            u.code == code && u.pos.d(*p) <= 49 && !t.ids.previous.contains_key(id)
        });
        if let Some((&id, &u)) = found.next() {
            if found.next().is_none()
                && !self
                    .prior_miners
                    .iter()
                    .any(|(k, q)| k == code && q.d(u.pos) <= 16)
                && u.hp == Some(100)
                && num(u.raw, "cargo") == Some(0)
            {
                self.guard = Some(Miner {
                    id,
                    code: code.clone(),
                    home: *p,
                    since: now,
                    last: None,
                    targets: Vec::new(),
                    reached: None,
                });
                a.events.push("outpost_new_miner");
            } else {
                a.events.push("outpost_uncertain_miner");
            }
            self.expecting = None;
        }
    }
    pub fn observe<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        m: &Investment,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let here = m.bridgehead().filter(|p| {
            m.bridgehead_ready()
                && t.w
                    .bases
                    .iter()
                    .any(|b| b.pos == *p && t.book.kind(b.code) == Kind::ConYard)
        });
        self.step(t, here, a, out);
    }
    fn step<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        here: Option<Cell>,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        if !active(t) {
            *self = Self::default();
            return;
        }
        self.issued = None;
        self.track(t, here, a);
        self.prior_miners =
            t.w.units
                .iter()
                .filter(|u| t.book.has_role(u.code, Role::Miner))
                .map(|u| (u.code.into(), u.pos))
                .collect();
        let Some(mut g) = self.guard.take() else {
            return;
        };
        let Some(u) = t.ids.get(g.id).filter(|u| u.code == g.code) else {
            return;
        };
        if a.occupied.contains(&g.id) {
            return;
        }
        let now = t.w.frame;
        let target = blocker(t, u, g.home, &g.targets);
        let can_continue = here.is_some_and(|p| p.d(g.home) <= 196)
            && now >= g.since
            && now - g.since < 352
            && t.w
                .bases
                .iter()
                .any(|b| b.pos == g.home && t.book.free_unit(b.code) == Some(&g.code));
        if let Some((at, p)) = g.last {
            let passed = t.ids.previous.get(&g.id).is_some_and(|&(from, ..)| {
                let (dx, dy) = (u.pos.0 - from.0, u.pos.1 - from.1);
                let (x, y) = (p.0 - from.0, p.1 - from.1);
                let dot = dx * x + dy * y;
                from.d(u.pos) <= 16 && dot > 0 && dot < from.d(u.pos) && x * dy == y * dx
            });
            // Entry into a cell and resolution of the crush can be separated
            // by more than one observation. Do not cancel it with a new order.
            if p == u.pos
                && can_continue
                && u.hp.unwrap_or(0) >= 70
                && t.intel
                    .targets
                    .iter()
                    .any(|e| e.enemy && e.center() == p && e.stats.crushable)
                && now.saturating_sub(*g.reached.get_or_insert(now)) < 32
            {
                a.occupied.insert(g.id);
                self.guard = Some(g);
                return;
            }
            if !passed
                && p != u.pos
                && now.saturating_sub(at) < 160
                && can_continue
                && blocker(t, u, g.home, &[]).is_some_and(|e| e.pos == p)
            {
                self.guard = Some(g);
                a.occupied.insert(t.ids.id(u));
                return;
            }
            a.events.push(if p == u.pos {
                "outpost_cross_cell"
            } else if passed {
                "outpost_cross_segment"
            } else {
                "outpost_cross_unconfirmed"
            });
            g.last = None;
        }
        if can_continue
            && g.targets.len() < 3
            && let Some(e) = target
        {
            a.occupied.insert(g.id);
            out.push((244, Intent::Interact(u, "move_target", e)));
            self.issued = Some((g.id, e.pos));
            self.guard = Some(g);
        } else if !g.targets.is_empty() {
            resume(t, u, g.home, a, out);
            a.events.push("outpost_miner_released");
        }
    }

    pub fn submitted(&mut self, t: &Turn, m: &Investment, orders: &[String], a: &mut Activity) {
        self.accept(
            t,
            m.bridgehead().filter(|_| m.bridgehead_ready()),
            orders,
            a,
        );
    }
    fn accept(&mut self, t: &Turn, here: Option<Cell>, orders: &[String], a: &mut Activity) {
        if !active(t) {
            return;
        }
        if let Some(p) = here {
            for &o in &t.w.offers {
                if o["kind"] != "place" || !orders.iter().any(|s| o["id"] == *s) {
                    continue;
                }
                let Some(q) = Cell::at(o).filter(|q| q.d(p) <= 196) else {
                    continue;
                };
                let c = text(o, "type");
                if !(o["category"] == "defense"
                    || matches!(
                        t.book.kind(c),
                        Kind::Refinery | Kind::Barracks | Kind::Factory
                    ))
                {
                    continue;
                }
                if self.placements.iter().any(|(k, p, _)| k == c && *p == q) {
                    continue;
                }
                self.placements.push((c.into(), q, t.w.frame));
                a.events.push(if t.book.kind(c) == Kind::Refinery {
                    "outpost_refinery_sent"
                } else if o["category"] == "defense" {
                    "outpost_defense_sent"
                } else {
                    "outpost_producer_sent"
                });
            }
        }
        if let Some((id, p)) = self.issued.take()
            && let Some(u) = t.ids.get(id)
            && let Some(g) = self.guard.as_mut().filter(|g| g.id == id)
            && orders.iter().any(|s| {
                let mut fields = s.split(':');
                fields.next() == Some("r")
                    && fields.nth(1) == Some("move_target")
                    && fields.next() == Some(u.id)
                    && fields
                        .next()
                        .and_then(|k| t.w.targets.get(k))
                        .is_some_and(|e| e.pos == p)
            })
        {
            g.targets.push(p);
            g.reached = None;
            g.last = Some((t.w.frame, p));
            a.events.push("outpost_cross_sent");
        }
    }
}
