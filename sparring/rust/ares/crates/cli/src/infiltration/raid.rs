//! Solo opportunities. The objective is a remembered site, never a target token.
//! Travel, disguise, entry orders and outcomes are four separate observations.
use super::*;
mod refuge;
use crate::execute::{Dispatch, Issued};
use ares_search::SCALE;
use refuge::Recall;

#[derive(Default)]
pub(super) struct Expedition {
    trip: Option<Trip>,
    retreat: Option<Recall>,
    pending: Option<Pending>,
    // Even an adjacent disappearance is not proof. Postpone repeats without
    // adding stolen funds, veteran status or an outage to the state.
    defer: Vec<(Site, Benefit, u32)>,
    next: u32,
    rest: u32,
}
struct Trip {
    id: Actor,
    site: Site,
    kind: Benefit,
    since: u32,
    expected: u32,
    progress: u32,
    last: Cell,
    // Navigation may replace a flank with a short first step. Preserve both.
    leg: Option<(Cell, u32)>,
    flank: Option<Cell>,
    closest: i32,
    advanced: u32,
    mask: Option<Mask>,
    sent: Option<u32>,
    denied: Option<u32>,
}
struct Prospect {
    site: Site,
    kind: Benefit,
    value: i32,
    remote: bool,
    eta: u32,
    live: bool,
}
enum Pending {
    Route,
    Return,
    Halt(String),
    Mask(String, Mask),
    Entry(String),
}

fn observed(t: &Turn, site: &Site) -> bool {
    t.intel.knowledge.contacts.iter().any(|c| {
        c.fixed
            && c.quality >= 40
            && c.health > 0
            && c.owner == site.owner
            && c.code == site.code
            && c.cell == site.pos
            && t.w.frame.saturating_sub(c.seen) <= 2700
    }) && !t.w.bases.iter().any(|b| b.pos == site.pos)
        && !t
            .w
            .targets
            .values()
            .any(|o| o.pos == site.pos && o.category == "building" && !site.matches(*o))
}

fn targets<'w>(t: &'w Turn, from: Cell) -> impl Iterator<Item = Prospect> + 'w {
    let speed = spy_profile(t).speed.max(1);
    let now = t.w.frame;
    let grid = grid::Windows::read(t);
    let visible = t.intel.targets.iter().filter_map(|&x| {
        let k = benefit(t, x)?;
        Some((Site::from(x.object), k, 100, true))
    });
    let memory = t.intel.knowledge.contacts.iter().filter_map(move |c| {
        if !c.fixed
            || c.category != "building"
            || c.quality < 40
            || c.health <= 0
            || c.seen >= now
            || now - c.seen > 2700
        {
            return None;
        }
        let k = classify(t, &c.code, t.book.get(&c.code, "building", 0, None))?;
        let site = Site {
            code: c.code.clone(),
            owner: c.owner.clone(),
            pos: c.cell,
        };
        observed(t, &site).then_some((site, k, c.quality.min(85), false))
    });
    visible
        .chain(memory)
        .filter_map(move |(site, kind, q, live)| {
            let dest = site.pos;
            let gap = from.d(dest).isqrt();
            if site.owner.is_empty() || !t.map.in_playfield(dest) || blocked(t, dest, dest) {
                return None;
            }
            let eta = gap * SCALE / speed;
            let moving =
                t.w.units
                    .iter()
                    .filter(|u| u.pos.d(dest) <= 324 && (u.category == "vehicle" || screen(**u)))
                    .take(2)
                    .count();
            let remote = grid.remote(kind, &site.owner, dest, eta);
            let mut v = utility(t, kind, &site.owner, dest, moving, remote);
            if kind == Benefit::Cash {
                // Income is a prospect signal. The opponent's spendable balance is unknown.
                let stream = t
                    .intel
                    .knowledge
                    .enemies
                    .get(&site.owner)
                    .map_or(0, |e| e.income900_estimate().clamp(0, 3200) as i32);
                v += (500 + stream / 3) * t.book.spy_percent.clamp(0, 100) / 50;
            }
            if kind == Benefit::Power && moving >= 2 && t.book.spy_blackout > 0 {
                v += ((t.book.spy_blackout.min(1000) as i32) * 2 - eta).max(0) / 2;
            }
            // Bound distance discount: a useful map-length mission can still beat idling.
            let value = (i64::from(v) * i64::from(q) * 2700 / (100 * i64::from(2700 + eta))) as i32;
            Some(Prospect {
                site,
                kind,
                eta: eta as u32,
                value,
                remote,
                live,
            })
        })
}

pub(super) fn recruit(t: &Turn) -> Vec<(u8, &'static str)> {
    if !t.policy.knobs.on("spy-raids") {
        return vec![];
    }
    let Some(origin) =
        t.w.bases
            .iter()
            .find(|b| t.book.kind(b.code) == Kind::Barracks)
    else {
        return vec![];
    };
    let value = targets(t, origin.pos)
        .filter(|p| p.live || p.kind == Benefit::Cash)
        .map(|p| p.value)
        .max()
        .unwrap_or_default();
    let cost = spy_profile(t).price;
    if value >= cost.saturating_mul(3) / 4 {
        vec![(if value >= 1600 { 228 } else { 222 }, "SPY")]
    } else {
        vec![]
    }
}

// Give the safe-path planner a real intermediate goal if the direct approach
// crosses a detector. Test both segments, including recent unseen hazards.
fn flank(t: &Turn, from: Cell, to: Cell) -> Option<Cell> {
    if !blocked(t, from, to) {
        return Some(to);
    }
    let d = from.d(to).isqrt().max(1);
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    [2, 1, 3]
        .into_iter()
        .flat_map(|n| {
            [8, 13, 20, 30].into_iter().flat_map(move |width| {
                [-1, 1].into_iter().map(move |side| {
                    Cell(
                        from.0 + dx * n / 4 - side * dy * width / d,
                        from.1 + dy * n / 4 + side * dx * width / d,
                    )
                })
            })
        })
        .filter(|&p| {
            t.map.in_playfield(p)
                && t.map.walk(p)
                && !t.map.obstruction(p)
                && !blocked(t, from, p)
                && !blocked(t, p, to)
        })
        .min_by_key(|&p| (from.d(p).isqrt() + p.d(to).isqrt(), p))
}

fn approach(t: &Turn, from: Cell, to: Cell) -> Cell {
    // A building anchor is blocked in the navigation grid. Stop a few cells
    // short, refresh the live alias and let the engine select the entrance.
    (-3i32..=3)
        .flat_map(|x| (-3i32..=3).map(move |y| Cell(to.0 + x, to.1 + y)))
        .filter(|&p| {
            (4..=15).contains(&p.d(to))
                && t.map.in_playfield(p)
                && t.map.walk(p)
                && !t.map.obstruction(p)
                && !t.w.bases.iter().any(|b| b.pos == p)
                && !blocked(t, p, p)
        })
        .min_by_key(|&p| (from.d(p), p))
        .unwrap_or(to)
}

impl Expedition {
    pub(super) fn diagnostic(&self) -> Option<serde_json::Value> {
        if let Some(r) = &self.retreat {
            return Some(
                serde_json::json!({"returning":true,"at":[r.last.0,r.last.1],
                "leg":r.leg.map(|(p,f)|(p.0,p.1,f))}),
            );
        }
        let q = self.trip.as_ref()?;
        Some(serde_json::json!({
            "at":[q.last.0,q.last.1], "target":[q.site.code,q.site.pos.0,q.site.pos.1],
            "owner":q.site.owner,"started":q.since, "lastAdvance":q.advanced,
            "flank":q.flank.map(|p|[p.0,p.1]),"leg":q.leg.map(|(p,f)|(p.0,p.1,f)),
            "patrolSince":q.denied,"entryOrder":q.sent,"maskOrder":q.mask.as_ref().map(|m|m.at)
        }))
    }
    pub(super) fn resting(&self, now: u32) -> bool {
        now < self.rest
    }
    pub(super) fn active(&self) -> bool {
        self.trip.is_some()
    }

    fn cancel(&mut self, now: u32, a: &mut Activity, event: &'static str) {
        if let Some(q) = self.trip.take() {
            let likely = q.sent.is_some() && q.last.d(q.site.pos) <= 36;
            let pause = if likely
                && matches!(
                    q.kind,
                    Benefit::Infantry | Benefit::Vehicles | Benefit::Tech
                ) {
                7200
            } else if likely {
                1350
            } else {
                480
            };
            if self.defer.len() >= 16 {
                self.defer.remove(0);
            }
            if matches!(
                event,
                "raid_target_lost" | "raid_abort" | "raid_stalled" | "raid_guarded"
            ) {
                self.retreat = Some(Recall {
                    id: q.id,
                    leg: None,
                    last: q.last,
                    moved: now,
                });
            }
            self.defer.push((q.site, q.kind, now.saturating_add(pause)));
            self.next = now.saturating_add(96);
            self.rest = now.saturating_add(if likely { 540 } else { 900 });
            a.interrupted += 1;
            a.events.push(event);
        }
    }

    fn choose(&self, t: &Turn, u: Object) -> Option<Prospect> {
        targets(t, u.pos)
            .filter(|p| p.value > 0 && (t.map.has_terrain() || u.pos.d(p.site.pos) > 1600))
            .filter(|p| {
                !self.defer.iter().any(|(site, kind, _)| {
                    p.site == *site
                        || p.kind == *kind
                            && matches!(kind, Benefit::Infantry | Benefit::Vehicles)
                            && site.owner == p.site.owner
                })
            })
            .max_by_key(|p| (p.value, p.live, p.site.pos))
    }

    pub(super) fn plan<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        self.pending = None;
        let w = t.w;
        let now = w.frame;
        self.defer.retain(|q| q.2 > now);
        if let Some(q) = &self.trip {
            if t.ids
                .get(q.id)
                .is_none_or(|u| !t.book.has_role(u.code, UnitRole::Spy))
            {
                let near = q.sent.is_some_and(|f| now - f <= 240) && q.last.d(q.site.pos) <= 36;
                self.cancel(
                    now,
                    a,
                    if near {
                        "raid_entry_unconfirmed"
                    } else {
                        "raid_missing"
                    },
                );
                return;
            }
            if a.occupied.contains(&q.id) || a.riders.contains_key(&q.id) {
                self.cancel(now, a, "raid_preempted");
                return;
            }
        } else {
            if let Some(r) = &self.retreat
                && (now < self.next
                    || t.ids.get(r.id).is_none_or(|u| {
                        u.hp.unwrap_or_default() < 50 || self.choose(t, u).is_none()
                    }))
            {
                self.recall(t, a, out);
                return;
            }
            self.retreat = None;
            let Some((&id, &u)) = t.ids.units.iter().find(|(k, u)| {
                t.book.has_role(u.code, UnitRole::Spy)
                    && u.hp.unwrap_or_default() >= 50
                    && !a.occupied.contains(k)
                    && !a.riders.contains_key(k)
                    && t.book.known(u.code)
                    && t.book.profile(**u).spy
            }) else {
                return;
            };
            if now < self.next {
                a.occupied.insert(id);
                return;
            }
            let Some(p) = self.choose(t, u) else {
                if t.map.has_terrain()
                    && (t.intel.targets.iter().any(|&x| benefit(t, x).is_some())
                        || !self.defer.is_empty())
                {
                    a.occupied.insert(id);
                }
                return;
            };
            a.opportunities += 1;
            a.events.push(match p.kind {
                Benefit::Cash => "raid_cash",
                Benefit::Power => "raid_power",
                Benefit::Tech => "raid_tech",
                Benefit::Vehicles => "raid_vehicles",
                Benefit::Infantry => "raid_infantry",
            });
            if p.remote {
                a.events.push("raid_remote_power");
            }
            if !p.live {
                a.events.push("raid_revisit");
            }
            self.trip = Some(Trip {
                id,
                site: p.site,
                kind: p.kind,
                since: now,
                progress: now,
                last: u.pos,
                expected: p.eta,
                flank: None,
                closest: i32::MAX,
                advanced: now,
                mask: None,
                sent: None,
                denied: None,
                leg: None,
            });
        }
        let Some(q) = self.trip.as_mut() else { return };
        let Some(u) = t.ids.get(q.id) else { return };
        a.occupied.insert(q.id);
        let dest = q.site.pos;
        let goal = t
            .intel
            .targets
            .iter()
            .find(|x| q.site.matches(x.object) && benefit(t, **x) == Some(q.kind));
        if q.last != u.pos {
            q.progress = now;
            q.last = u.pos;
        }
        let gap = u.pos.d(dest);
        if gap < q.closest {
            q.closest = gap;
            q.advanced = now;
        }
        let guarded = blocked(t, dest, dest);
        // Cancelling a running entry at the door makes a slower operative
        // turn around in front of a faster pursuer. Only finish a previously
        // issued entry while the same live target and forward progress remain.
        // A dog at an untried site never permits a new attempt.
        let closing = gap <= 16
            && goal.is_some()
            && now.saturating_sub(q.advanced) < 96
            && q.sent.is_some_and(|f| now.saturating_sub(f) < 320);
        if closing
            && guarded
            && t.intel.targets.iter().any(|x| {
                x.enemy
                    && x.stats.detector
                    && x.object.category != "building"
                    && x.stats.speed >= t.book.profile(u).speed
                    && x.center().d(dest) <= 64
            })
        {
            a.events.push("raid_finish_entry");
            return;
        }
        let reject = if goal.is_none() && !observed(t, &q.site) {
            Some("raid_target_lost")
        } else if u.hp.unwrap_or(0) < 35 {
            Some("raid_abort")
        } else if guarded && q.denied.is_some_and(|at| now - at >= 480) {
            Some("raid_guarded")
        } else if guarded {
            self.pending = q.wait_outside(t, u, a, out);
            return;
        } else if now - q.progress > 224
            || now - q.advanced > 720
            || now - q.since > q.expected.saturating_mul(3).clamp(900, 7200)
        {
            Some("raid_stalled")
        } else {
            None
        };
        if let Some(reason) = reject {
            if u.can("stop") && (q.leg.is_some() || q.sent.is_some()) {
                out.push((239, Intent::Stance(u, "stop")));
            }
            self.cancel(now, a, reason);
            return;
        }
        if q.denied.take().is_some() {
            q.advanced = now;
            q.progress = now;
            a.events.push("raid_window");
        }
        if q.sent
            .is_some_and(|f| now - f < 160 || now - f < 480 && now - q.advanced < 96)
        {
            return;
        }
        if q.mask.is_none()
            && let Some((order, model)) = w
                .actions(u)
                .filter(|o| o["kind"] == "disguise")
                .filter_map(|o| {
                    let x = *w.targets.get(text(o, "target"))?;
                    (w.enemy(x.id)
                        && x.category == "infantry"
                        && !t.book.has_role(x.code, UnitRole::Spy)
                        && !t.book.profile(x).detector)
                        .then_some((o, x))
                })
                .min_by_key(|(_, x)| {
                    (
                        text(x.raw, "owner") != q.site.owner,
                        !SCREEN.contains(&x.code),
                        x.pos.d(u.pos),
                    )
                })
        {
            self.pending = Some(Pending::Mask(
                text(order, "id").to_owned(),
                Mask {
                    code: model.code.to_owned(),
                    owner: text(model.raw, "owner").to_owned(),
                    at: now,
                },
            ));
            out.push((237, Intent::Offered(order)));
            a.events.push("raid_disguise");
            return;
        }
        if gap <= 64
            && !blocked(t, u.pos, dest)
            && let Some(x) = goal
            && let Some(o) = w
                .actions(u)
                .find(|o| o["kind"] == "infiltrate" && o["target"] == x.object.id)
        {
            self.pending = Some(Pending::Entry(text(o, "id").to_owned()));
            out.push((239, Intent::Offered(o)));
            a.events.push("raid_infiltrate");
            return;
        }
        if !u.can("march") || gap <= 4 {
            return;
        }
        if let Some((p, at)) = q.leg
            && u.pos != p
            && !blocked(t, u.pos, p)
            && (now - q.progress < 96 || now - at < 96)
        {
            return;
        }
        let p = approach(t, u.pos, dest);
        // Stay on the chosen side until the control point is reached or a
        // newly observed detector invalidates it. Otherwise a short A* turn
        // can make the straight segment look clear for just one tick.
        let pinned = q
            .flank
            .filter(|&way| u.pos.d(way) > 4 && !blocked(t, u.pos, way));
        let Some(way) = pinned.or_else(|| flank(t, u.pos, p)) else {
            if u.can("stop") && q.leg.take().is_some() {
                out.push((239, Intent::Stance(u, "stop")));
            }
            a.events.push("raid_wait_detector");
            return;
        };
        q.flank = (way != p).then_some(way);
        if u.pos.d(way) > 1 {
            out.push((199, Intent::Route(u, way, false)));
            self.pending = Some(Pending::Route);
            a.events.push(if way == p {
                "raid_transit"
            } else {
                "raid_detour"
            });
        }
    }

    pub(super) fn submitted(&mut self, t: &Turn, orders: &[String], dispatch: &Dispatch) {
        if let Some(r) = self.retreat.as_mut() {
            if matches!(self.pending.take(), Some(Pending::Return))
                && let Some(&Issued::March(p, false)) = dispatch.get(&r.id)
            {
                r.leg = Some((p, t.w.frame));
            }
            return;
        }
        let Some(q) = self.trip.as_mut() else { return };
        match self.pending.take() {
            Some(Pending::Halt(key)) if orders.contains(&key) => {
                q.leg = None;
                q.sent = None;
            }
            Some(Pending::Route) => {
                if let Some(&Issued::March(p, false)) = dispatch.get(&q.id) {
                    q.leg = Some((p, t.w.frame));
                }
            }
            Some(Pending::Mask(key, mask)) if orders.contains(&key) => {
                q.mask = Some(mask);
                q.leg = None;
            }
            Some(Pending::Entry(key)) if orders.contains(&key) => {
                q.sent = Some(t.w.frame);
                q.leg = None;
            }
            _ => {}
        }
    }
}
