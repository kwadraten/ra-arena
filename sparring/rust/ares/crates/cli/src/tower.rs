//! Direct the guns the current referee frame actually offers. A tower can
//! still acquire targets on its own. Avoid resetting a charge every 16 frames.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Effect, Stats},
    strategic::{Target, point, price},
    world::*,
};
use ares_search::SCALE;
use serde_json::Value;
use std::{cmp::Reverse, collections::BTreeMap};

pub fn disguises(s: Stats) -> bool {
    s.spy || s.disguised_still
}

/// An object order always requires this frame's enemy alias. The public name
/// of force_attack_target is force_attack, distinguished by a target field.
pub fn direct<'a>(w: &World<'a>, u: Object, t: Target) -> Option<&'a Value> {
    if !t.enemy || !w.enemy(t.object.id) {
        return None;
    }
    w.actions(u)
        .filter(|a| {
            a["target"] == t.object.id
                && (a["kind"] == "attack" || disguises(t.stats) && a["kind"] == "force_attack")
        })
        .max_by_key(|a| a["kind"] == "force_attack")
}

#[derive(Default)]
pub struct Defense {
    last: BTreeMap<Cell, Lock>,
    spent: BTreeMap<Cell, u32>,
    pending: Vec<Request>,
    pub log: Vec<Value>,
}
struct Lock {
    tower: String,
    code: String,
    owner: String,
    cell: Cell,
    ground: bool,
    issued: u32,
    ready: u32,
}
struct Request {
    key: String,
    at: Cell,
    lock: Lock,
    diagnostic: Option<Value>,
}
#[derive(Clone, Copy)]
struct Aim<'a> {
    order: &'a Value,
    site: Cell,
    value: i32,
    cell: Cell,
    hp: i32,
    damage: i32,
    reload: i32,
    urgency: u8,
    reason: &'static str,
}
impl Aim<'_> {
    fn ground(self) -> bool {
        text(self.order, "target").is_empty()
    }
}

/// Protect the whole footprint of an exposed refinery or yard, not just
/// the top-left cell. Unknown allied types fall back to a one-cell object.
fn safe(t: &Turn, p: Cell, radius: i32) -> bool {
    let clear = |q: Cell, size: (i32, i32)| {
        let nearest = Cell(
            p.0.clamp(q.0, q.0 + size.0.max(1) - 1),
            p.1.clamp(q.1, q.1 + size.1.max(1) - 1),
        );
        point(p).distance(point(nearest)) > radius + SCALE
    };
    !t.w.bases
        .iter()
        .chain(&t.w.units)
        .any(|&u| !clear(u.pos, t.book.profile(u).footprint))
        && !list(t.w.view, "allies").iter().any(|r| {
            Cell::at(r).is_some_and(|c| {
                !clear(
                    c,
                    t.book
                        .get(text(r, "type"), text(r, "category"), 0, None)
                        .footprint,
                )
            })
        })
        && !t
            .w
            .targets
            .values()
            .any(|&u| !clear(u.pos, t.book.profile(u).footprint))
}

/// Memory can rank a currently offered ground cell but cannot supply an
/// object handle. Check each negative gate even for a matching tree change.
pub fn lost_target(t: &Turn, p: Cell) -> Option<Stats> {
    if !t.map.visible(p) || !t.policy.knobs.on("security") {
        return None;
    }
    let k = &t.intel.knowledge;
    k.contacts
        .iter()
        .filter(|c| !c.fixed && c.cell == p && c.quality < 100)
        .find_map(|c| {
            let age = t.w.frame.saturating_sub(c.seen);
            let s = t.book.get(&c.code, &c.category, 0, None);
            let stationary =
                s.disguised_still && (age <= 32 || age <= 96 && k.suspicious.contains(&p));
            let spy = s.spy
                && age <= 16
                && t.w
                    .bases
                    .iter()
                    .any(|&b| b.pos.d(p) <= 49 && t.book.profile(b).spyable);
            (age > 0 && (stationary || spy)).then_some(s)
        })
}

pub fn clear_shot(t: &Turn, s: Stats, p: Cell, enemy: &Stats) -> bool {
    let gun = s.primary;
    gun.effect == Effect::Damage
        && gun.ground
        && !gun.suicide
        && !gun.inaccurate
        && !gun.arcing
        && gun.damage(enemy) > 0
        && safe(t, p, gun.radius)
}

fn aimed<'a>(
    t: &Turn<'_, 'a>,
    b: Object,
    s: Stats,
    e: Target<'a>,
    order: &'a Value,
) -> Option<Aim<'a>> {
    let hit = s.hit(&e.stats);
    let control = s.can_control(&e.stats);
    if control
        && t.policy.knobs.on("mind")
        && t.intel
            .knowledge
            .links
            .count(crate::psychic::Host::Site(b.pos))
            >= usize::from(s.control_slots)
    {
        return None;
    }
    if hit.damage <= 0 && !control {
        return None;
    }
    // The judge knows the live foundations, firing height and power state.
    // Full range validation stays there. Do not substitute the anchor distance.
    let hp = crate::calibration::bucket(e.stats.full, e.object.hp.unwrap_or(100))
        .map_or(e.stats.full, |v| v.1)
        .max(1);
    let damage = if control {
        0
    } else {
        hit.damage
            .saturating_mul(i32::from(hit.burst.clamp(1, 4)))
            .min(100000)
    };
    let reload = if control {
        s.primary.reload
    } else {
        hit.reload
    }
    .max(1);
    let rounds = if control {
        1
    } else {
        (hp + damage - 1) / damage
    };
    let enemy = e.stats;
    let breach = crate::watch::threat(t, e).map_or(0, |v| v.0);
    let rush = enemy.engineer || enemy.spy || enemy.demolition;
    let (urgency, reason, extra) = if rush {
        (247, "intrusion", 14500 + breach)
    } else if enemy.primary.effect == Effect::Parasite || enemy.primary.effect == Effect::Control {
        (232, "disable", 7800)
    } else if enemy.disguised_still {
        (227, "disguise", 6000)
    } else if !control
        && (enemy.building || rounds > 2 || (e.danger == 0 && e.object.hp.unwrap_or(100) > 30))
    {
        // Issuing an ordinary heavy-target order can interrupt a better
        // automatic acquisition, even when the seat has no other contact.
        // Keep automatic fire unless the visible target is worth finishing.
        return None;
    } else {
        (207, "exchange", 0)
    };
    // Approximate value removed per time to finish, including a site under
    // immediate fire. Cap nominal sticker price so a yard does not hide a prism.
    let retaliation = enemy.hit(&s);
    let distance = point(b.pos).distance(point(e.center()));
    let soon = retaliation.damage > 0 && distance <= retaliation.range + SCALE;
    let exposed = if soon {
        (retaliation.damage * 100 / retaliation.reload.max(1)).min(3000)
    } else {
        0
    };
    let at_risk = price(enemy).min(4000) + e.danger.min(2000) * 3 + exposed;
    let finish = (rounds - 1).saturating_mul(reload).min(3000);
    let value = extra
        + at_risk * 200 / (48 + finish)
        + 4000 / rounds.max(1)
        + if rounds == 1 { 1800 } else { 0 }
        - distance / 24;
    Some(Aim {
        order,
        site: b.pos,
        value,
        cell: e.center(),
        hp,
        damage,
        reload,
        urgency,
        reason,
    })
}

impl Defense {
    fn options<'a>(&self, t: &Turn<'_, 'a>, a: &Activity, b: Object<'a>) -> Vec<Aim<'a>> {
        let s = a
            .positions
            .get(&b.pos)
            .copied()
            .unwrap_or_else(|| t.book.profile(b));
        if s.powered && s.power < 0 && t.w.surplus.is_some_and(|v| v < 0) {
            return vec![];
        }
        let mut options = Vec::new();
        for order in t.w.actions(b) {
            if !matches!(text(order, "kind"), "attack" | "force_attack") {
                continue;
            }
            let alias = text(order, "target");
            if !alias.is_empty() {
                if let Some(e) = t.intel.by_id(alias)
                    && direct(t.w, b, e).is_some_and(|best| best["id"] == order["id"])
                    && let Some(aim) = aimed(t, b, s, e, order)
                {
                    options.push(aim);
                }
            } else if order["kind"] == "force_attack"
                && let Some(p) = Cell::at(order)
                && !self.spent.contains_key(&p)
                && let Some(enemy) = lost_target(t, p)
                && clear_shot(t, s, p, &enemy)
            {
                options.push(Aim {
                    order,
                    site: b.pos,
                    value: 9700,
                    cell: p,
                    hp: enemy.full,
                    damage: 0,
                    reload: s.primary.reload.max(1),
                    urgency: 213,
                    reason: "recent_cell",
                });
            }
        }
        options
    }

    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        self.pending.clear();
        self.log.clear();
        let w = t.w;
        self.last.retain(|&p, l| {
            w.frame.saturating_sub(l.issued) <= 256
                && w.bases.iter().any(|b| b.pos == p && b.code == l.tower)
                && (l.ground
                    || w.targets.values().any(|e| {
                        w.enemy(e.id)
                            && e.code == l.code
                            && text(e.raw, "owner") == l.owner
                            && e.pos.d(l.cell) <= 4
                    }))
        });
        self.spent.retain(|_, f| w.frame.saturating_sub(*f) < 96);
        let mut guns = w
            .bases
            .iter()
            .copied()
            .filter(|u| w.by_actor.contains_key(u.id))
            .filter_map(|b| {
                let choices = self.options(t, a, b);
                (!choices.is_empty()).then_some((b, choices))
            })
            .collect::<Vec<_>>();
        guns.sort_by_key(|(b, v)| (v.len(), b.pos));
        let mut allocated = BTreeMap::<&str, i32>::new();
        for (b, choices) in guns {
            let last = self.last.get(&b.pos);
            let same = |x: Aim| {
                let Some(l) = last else { return false };
                !l.ground
                    && !x.ground()
                    && w.frame.saturating_sub(l.issued) < 64
                    && t.intel.by_id(text(x.order, "target")).is_some_and(|e| {
                        e.object.code == l.code
                            && text(e.object.raw, "owner") == l.owner
                            && e.center().d(l.cell) <= 4
                    })
            };
            let Some(aim) = choices
                .into_iter()
                .filter(|c| !c.ground() || !a.static_cells.contains(&c.cell))
                .max_by_key(|&c| {
                    let cover = allocated.get(text(c.order, "target")).copied().unwrap_or(0);
                    let continuity = if same(c) { 1500 } else { 0 };
                    (cover < c.hp, c.value + continuity, Reverse(c.cell))
                })
            else {
                continue;
            };
            let alias = text(aim.order, "target");
            let current = t.intel.by_id(alias);
            let remaining = last.map_or(0, |l| l.ready.saturating_sub(w.frame));
            let sticky = same(aim);
            // Suppress a duplicate order while the same target remains. The
            // reservation is for this decision only, and never implies a kill.
            if aim.ground() {
                a.static_cells.insert(aim.cell);
            } else if remaining <= 16 {
                *allocated.entry(alias).or_default() += aim.damage;
            }
            if sticky {
                continue;
            }
            if !aim.ground() && remaining <= 16 && aim.damage > 0 {
                *a.static_damage.entry(alias.to_owned()).or_default() += aim.damage;
            }
            out.push((aim.urgency, Intent::Offered(aim.order)));
            a.opportunities += 1;
            let lock = Lock {
                tower: b.code.to_owned(),
                code: current.map_or("", |e| e.object.code).to_owned(),
                owner: current
                    .map_or("", |e| text(e.object.raw, "owner"))
                    .to_owned(),
                cell: aim.cell,
                ground: aim.ground(),
                issued: w.frame,
                ready: w.frame.saturating_add(if remaining > 0 {
                    remaining
                } else {
                    aim.reload as u32
                }),
            };
            let diagnostic=t.policy.record_economy.then(||serde_json::json!({
                "site":[aim.site.0,aim.site.1],"gun":b.code,"reason":aim.reason,"kind":text(aim.order,"kind"),
                "target":lock.code,"cell":[aim.cell.0,aim.cell.1],"score":aim.value,"hpUpper":aim.hp,
                "forecast":aim.damage,"cooldown":remaining
            }));
            self.pending.push(Request {
                key: text(aim.order, "id").to_owned(),
                at: b.pos,
                lock,
                diagnostic,
            });
        }
    }

    pub fn submitted(&mut self, orders: &[String], a: &mut Activity) {
        for r in self.pending.drain(..) {
            let sent = orders.contains(&r.key);
            if let Some(mut row) = r.diagnostic {
                row["sent"] = sent.into();
                self.log.push(row);
            }
            if !sent {
                continue;
            }
            a.events.push(if r.lock.ground {
                "tower_recent_cell"
            } else {
                "tower_intercept"
            });
            if r.lock.ground {
                self.spent.insert(r.lock.cell, r.lock.issued);
            }
            self.last.insert(r.at, r.lock);
        }
    }
}
