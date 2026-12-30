//! A successful retreat removes harvesters from the threatened field as well.
//! The economic controller can relinquish a worker at any time. It never
//! orders unconfirmed refinery entry or treats a submitted move as a rescue.
use super::*;
use crate::execute::{Dispatch, Issued};

#[derive(Default)]
pub(super) struct Safety {
    trips: BTreeMap<Actor, Trip>,
    closed: BTreeMap<Cell, u32>,
}

struct Trip {
    from: Cell,
    start: u32,
    quiet: u32,
    sent: Option<(Cell, u32)>,
    requested: bool,
    released: bool,
    escaped: bool,
    loading: bool,
    cargo: i32,
}

/// Evaluate the same incoming fire at the hauler or its proposed destination.
pub(crate) fn risk_at(t: &Turn, u: Object, at: Cell) -> bool {
    let s = t.book.profile(u);
    let hp = (i64::from(s.full.max(1)) * i64::from(u.hp.unwrap_or(100)) / 100).max(1);
    let mut pressure = 0_i64;
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.center().d(at) <= 18 * 18)
    {
        let gap = point(e.center()).distance(point(at));
        if e.stats.can_parasite(&s) && gap <= e.stats.speed * 112 + 256 {
            return true;
        }
        let hit = e.stats.hit(&s);
        if hit.damage <= 0 {
            continue;
        }
        let left = (gap - hit.range).max(0);
        if left > 0 && e.stats.speed <= 0 {
            continue;
        }
        let eta = left / e.stats.speed.max(1);
        if eta > 144 {
            continue;
        }
        let rounds = if hit.suicide {
            1
        } else {
            1 + (144 - eta) / hit.reload.max(1)
        };
        pressure += i64::from(hit.damage) * i64::from(hit.burst.max(1)) * i64::from(rounds);
    }
    // A healthy armed miner can fend off light harassment. A fresh hit
    // shortens the reaction window, but a lone harmless scout never orders
    // the entire fleet home.
    let hurt = t
        .ids
        .previous
        .get(&t.ids.id(u))
        .and_then(|p| p.1)
        .zip(u.hp)
        .is_some_and(|(a, b)| a > b);
    pressure * if hurt { 6 } else { 3 } >= hp
}

/// Whether the load is worth a trip of its own. With less on board the way
/// home costs more than the rest of the load takes at the next deposit.
pub(super) fn loaded(cargo: i32, capacity: i32) -> bool {
    capacity > 0 && cargo * 4 >= capacity * 3
}

/// The hauler drives to a refinery or stands on its pad.
fn docking(u: Object) -> bool {
    matches!(text(u.raw, "mission"), "Enter" | "Unload")
}

/// A truck cannot outrun a jumping parasite. Stand only for a lethal shot
/// in reach this instant. A lost contact never confirms the target died.
fn counter<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    s: &Stats,
) -> Option<crate::execute::blow::Blow<'a>> {
    use crate::execute::blow::{Blow, blow};
    if t.policy.maritime()
        || t.map.atlas.oil_only
        || !t.policy.knobs.on("miner-counter")
        || docking(u)
        || t.ids.unloading.contains(u.id)
    {
        return None;
    }
    t.intel
        .targets
        .iter()
        .filter_map(|e| {
            if !e.enemy || e.stats.explodes || !e.stats.can_parasite(s) || !t.w.enemy(e.object.id) {
                return None;
            }
            let hit = s.hit(&e.stats);
            let gap = point(u.pos).distance(point(e.center()));
            if hit.damage < e.stats.hp(e.object) || !(hit.min..=hit.range).contains(&gap) {
                return None;
            }
            let order = if u.pursues(e.object.id) && u.raw["targetInRange"] == true {
                Blow::Hold
            } else {
                blow(t, u, e)?
            };
            Some((gap, order))
        })
        .min_by_key(|p| p.0)
        .map(|p| p.1)
}

/// The nearest refinery that nobody threatens.
fn haven<'a>(t: &Turn<'_, 'a>, u: Object) -> Option<Object<'a>> {
    t.w.bases
        .iter()
        .filter(|b| t.book.kind(b.code) == Kind::Refinery && t.book.deposits_at(u.code, b.code))
        .filter(|b| danger(t, dock(**b)) == 0)
        .min_by_key(|b| u.pos.d(dock(**b)))
        .copied()
}

fn refuge(t: &Turn, u: Object, used: &std::collections::BTreeSet<Cell>) -> Option<Cell> {
    let mut best = None;
    for &b in
        t.w.bases
            .iter()
            .filter(|b| t.book.kind(b.code) == Kind::Refinery && t.book.deposits_at(u.code, b.code))
            .take(12)
    {
        let gate = dock(b);
        if danger(t, gate) > 0 || gate.d(u.pos) < 6 * 6 {
            continue;
        }
        for (x, y) in [(3, 0), (0, 3), (0, -3), (-3, 3), (3, 3), (3, -3), (-3, -3)] {
            let p = Cell(gate.0 + x, gate.1 + y);
            if used.contains(&p)
                || !t.map.in_playfield(p)
                || !t.map.walk(p)
                || t.map.obstruction(p)
                || t.map.has_terrain() && !t.intel.directive.operation.connected(u.pos, p)
                || t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
                || t.w.bases.iter().any(|o| o.pos.d(p) <= 4)
                || t.w.units.iter().any(|o| o.id != u.id && o.pos == p)
            {
                continue;
            }
            let key = (u.pos.d(p), p);
            if best.is_none_or(|v| key < v) {
                best = Some(key);
            }
        }
    }
    best.map(|(_, p)| p)
}

impl Safety {
    pub(super) fn unsafe_field(&self, p: Cell) -> bool {
        self.closed.keys().any(|q| q.d(p) <= 10 * 10)
    }
    pub(super) fn plan<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("miner-safety")
            || !t.policy.knobs.on("economy")
            || !t.w.view["exploredTerrain"].is_array()
        {
            self.trips.clear();
            self.closed.clear();
            return;
        }
        let now = t.w.frame;
        self.closed.retain(|_, f| now < *f);
        self.trips.retain(|id, j| {
            j.requested = false;
            now.saturating_sub(j.start) < if j.released { 5400 } else { 2400 }
                && !a.occupied.contains(id)
                && t.ids.get(*id).is_some_and(|u| {
                    t.book.has_role(u.code, Role::Miner)
                        && t.book.mine_crew(u.code).is_none()
                        && u.can("march")
                        && num(u.raw, "cargo").is_some()
                })
        });
        let mut used = std::collections::BTreeSet::new();
        for (&id, &u) in t
            .ids
            .units
            .iter()
            .filter(|(_, u)| {
                t.book.has_role(u.code, Role::Miner) && t.book.mine_crew(u.code).is_none()
            })
            .take(32)
        {
            if a.occupied.contains(&id) || !u.can("march") || !t.book.known(u.code) {
                continue;
            }
            let Some(cargo) = num(u.raw, "cargo") else {
                continue;
            };
            let s = t.book.profile(u);
            if s.speed <= 0 || s.storage <= 0 || !(0..=s.storage).contains(&cargo) {
                continue;
            }
            let danger = risk_at(t, u, u.pos);
            if danger {
                // Coalesce nearby alarms, bounding work even when many
                // miners pass through the same contested field.
                let key = self
                    .closed
                    .keys()
                    .find(|p| p.d(u.pos) <= 36)
                    .copied()
                    .unwrap_or(u.pos);
                if self.closed.len() < 24 || self.closed.contains_key(&key) {
                    self.closed.insert(key, now.saturating_add(736));
                }
                if !a.breaking.contains(&id)
                    && let Some(aim) = counter(t, u, &s)
                {
                    a.occupied.insert(id);
                    a.breaking.insert(id);
                    if let crate::execute::blow::Blow::Give(fire) = aim {
                        out.push((241, fire));
                        a.events.push("miner_counterfire");
                    }
                    continue;
                }
                // The safe place for a load is the refinery itself. Beside it
                // the money waits on board until somebody sends for it.
                // A full chrono miner jumps there without an order.
                let jumps = cargo == s.storage && t.book.teleporter(u.code);
                if t.policy.knobs.on("cash-in")
                    && !jumps
                    && loaded(cargo, s.storage)
                    && u.can("enter")
                    && let Some(home) = haven(t, u)
                {
                    self.trips.remove(&id);
                    a.occupied.insert(id);
                    a.breaking.insert(id);
                    if !docking(u) {
                        out.push((206, Intent::Interact(u, "enter", home)));
                        a.events.push("miner_cash_in");
                    }
                    continue;
                }
                if let std::collections::btree_map::Entry::Vacant(entry) = self.trips.entry(id) {
                    // Do not cancel a full chrono miner's automatic teleport
                    // or a full truck already getting closer to a safe dock.
                    if cargo == s.storage
                        && (t.book.teleporter(u.code)
                            || t.ids.previous.get(&id).is_some_and(|v| {
                                t.w.bases.iter().any(|&b| {
                                    let gate = dock(b);
                                    t.book.deposits_at(u.code, b.code)
                                        && u.pos.d(gate) < v.0.d(gate)
                                        && super::danger(t, gate) == 0
                                })
                            }))
                    {
                        continue;
                    }
                    if refuge(t, u, &used).is_none() {
                        continue;
                    }
                    entry.insert(Trip {
                        from: u.pos,
                        start: now,
                        quiet: now,
                        sent: None,
                        requested: false,
                        released: false,
                        escaped: false,
                        loading: false,
                        cargo,
                    });
                    a.events.push("miner_at_risk");
                }
            }
            let Some(j) = self.trips.get_mut(&id) else {
                continue;
            };
            if danger {
                j.quiet = now;
            }
            if j.released {
                if !danger {
                    if cargo != j.cargo {
                        if !j.loading && j.escaped {
                            a.events.push("miner_cargo_changed_after_escape");
                        }
                        if cargo > j.cargo && !j.loading {
                            j.loading = true;
                            a.events.push("miner_loading_again");
                        }
                        if cargo == 0 && j.cargo > 0 {
                            a.events.push("miner_unloaded_after_retreat");
                            self.trips.remove(&id);
                        } else {
                            j.cargo = cargo;
                        }
                    }
                    continue;
                }
                j.released = false;
                j.loading = false;
                j.escaped = false;
                j.start = now;
                j.from = u.pos;
                j.sent = None;
            }
            let away = u.pos.d(j.from) >= 8 * 8;
            let quiet = now.saturating_sub(j.quiet);
            if !danger && (away && quiet >= 128 || quiet >= 448) {
                if j.sent.is_some() {
                    j.released = true;
                    j.escaped = away;
                    j.cargo = cargo;
                    if away {
                        a.events.push("miner_disengaged");
                    }
                } else {
                    self.trips.remove(&id);
                }
                continue;
            }
            if !danger
                && j.sent.is_some()
                && t.policy.knobs.on("miner-cycle")
                && t.w.bases.iter().any(|&b| {
                    t.book.deposits_at(u.code, b.code)
                        && u.pos.d(dock(b)) <= 36
                        && super::danger(t, dock(b)) == 0
                })
            {
                a.occupied.insert(id);
                continue;
            }
            let Some(p) = refuge(t, u, &used) else {
                continue;
            };
            used.insert(p);
            a.occupied.insert(id);
            a.breaking.insert(id);
            if j.sent
                .is_none_or(|(leg, f)| u.pos.d(leg) <= 1 || now.saturating_sub(f) >= 128)
            {
                j.requested = true;
                out.push((206, Intent::Route(u, p, false)));
                a.events.push("miner_escape_route");
            }
        }
    }
    // The evacuation march replaces the engine's Harvest mission. An
    // unchanged partial load needs a fresh *offered* harvest, not a guessed
    // refinery entry. If the sampling rays miss, approach an adjacent tile
    // so the engine can offer the interaction on the next observation.
    pub(super) fn rejoin<'a>(
        &self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        id: Actor,
        car: &Miner,
        used: &mut std::collections::BTreeSet<Cell>,
    ) -> bool {
        if !t.policy.knobs.on("miner-restart")
            || !t.policy.knobs.on("miner-safety")
            || !t.policy.knobs.on("economy")
            || !t.w.view["exploredTerrain"].is_array()
        {
            return false;
        }
        let now = t.w.frame;
        let recovering = self.trips.get(&id).filter(|j| j.released && !j.loading);
        // A previous movement mission may outlive its escort, task or
        // observation history. Empty vehicles can also park on dry ground
        // without a local harvest offer. Give the normal return / gather
        // cycle at least two ticks of the rules-specific gather clock.
        let dry = car.cargo == 0 && t.policy.knobs.on("empty-miner");
        let observed = now.saturating_sub(car.still_since);
        let idle = recovering.is_none()
            && if dry {
                observed >= 384.max(2 * t.book.gather.clamp(1, 901) as u32)
            } else {
                t.policy.knobs.on("miner-cycle") && car.cargo > 0 && observed >= 384
            };
        if !idle && recovering.is_none() {
            return false;
        }
        let Some(u) = t.ids.get(id) else {
            return false;
        };
        if idle
            && (!t.book.known(u.code)
                || !u.can("march")
                || car.cargo >= t.book.profile(u).storage
                || risk_at(t, u, u.pos)
                || self.trips.get(&id).is_some_and(|j| !j.released))
        {
            return false;
        }
        if idle && dry && car.last.is_some_and(|f| now.saturating_sub(f) < 448) {
            return true;
        }
        if recovering.is_some_and(|j| now.saturating_sub(j.quiet) < 160)
            || now % 64 >= 16
            || car.last.is_some_and(|f| now.saturating_sub(f) < 224)
        {
            return true;
        }
        let Some(home) =
            t.w.bases
                .iter()
                .filter(|b| {
                    t.book.kind(b.code) == Kind::Refinery
                        && t.book.deposits_at(u.code, b.code)
                        && danger(t, dock(**b)) == 0
                })
                .min_by_key(|b| u.pos.d(dock(**b)))
        else {
            return true;
        };
        if t.policy.knobs.on("cash-in")
            && loaded(car.cargo, t.book.profile(u).storage)
            && u.can("enter")
        {
            // Another field would only add a second walk to the one home.
            if !docking(u) {
                out.push((177, Intent::Interact(u, "enter", *home)));
                a.occupied.insert(id);
                a.events.push("miner_cash_in");
            }
            return true;
        }
        let gate = dock(*home);
        let radius = if idle && t.map.has_terrain() { 56 } else { 36 };
        let legal = |p: Cell| {
            !self.unsafe_field(p)
                && p.d(gate) <= radius * radius
                && !t.map.obstruction(p)
                && (!t.map.has_terrain() || t.intel.directive.operation.connected(u.pos, p))
                && !t.intel.knowledge.avoid(u.pos, p)
                && !t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
                && danger(t, p) == 0
        };
        let free =
            |p: Cell| !used.contains(&p) && !t.w.units.iter().any(|o| o.id != u.id && o.pos == p);
        if let Some((_, p, action)) =
            t.w.actions(u)
                .filter(|o| o["kind"] == "harvest")
                .filter_map(|o| {
                    let p = Cell::at(o)?;
                    let rich = t.w.ore_at(p)?;
                    (free(p) && legal(p)).then(|| {
                        (
                            cells(u.pos, p) + cells(p, gate) - if rich { 8 } else { 0 },
                            p,
                            o,
                        )
                    })
                })
                .min_by_key(|(v, p, _)| (*v, *p))
        {
            out.push((177, Intent::Offered(action)));
            used.insert(p);
            a.occupied.insert(id);
            if idle {
                a.events.push("miner_idle_retry");
            }
            if idle && dry {
                a.events.push("miner_empty_retry");
            }
            a.events.push("miner_restart_offer");
            return true;
        }
        if !u.can("march") || t.ids.previous.get(&id).is_some_and(|s| s.0 != u.pos) {
            return true;
        }
        let mut candidates =
            t.w.ores
                .iter()
                .filter(|(p, _)| {
                    p.d(gate) <= radius * radius && p.d(u.pos) <= (radius + 8).pow(2) && free(*p)
                })
                .map(|&(p, g)| (cells(u.pos, p) + cells(p, gate) - if g { 8 } else { 0 }, p))
                .collect::<Vec<_>>();
        // The sampled terrain list can miss ore that is still visible on
        // the explored terrain layer. Approach it without inventing a
        // harvest token. Only the next observation may permit that order.
        if idle && t.map.has_terrain() {
            for f in t
                .map
                .atlas
                .fields
                .iter()
                .filter(|f| f.pos.d(gate) <= radius * radius)
                .take(12)
            {
                let c = f.pos;
                let p = (-8..=8)
                    .flat_map(|x| (-8..=8).map(move |y| Cell(c.0 + x, c.1 + y)))
                    .filter(|&q| {
                        t.map.visible(q)
                            && matches!(t.map.surface(q), Some((_, _, Some(5))))
                            && free(q)
                    })
                    .min_by_key(|q| q.d(u.pos));
                if let Some(p) = p {
                    candidates.push((cells(u.pos, p) + cells(p, gate), p));
                }
            }
        }
        candidates.sort_unstable();
        for (_, p) in candidates.into_iter().take(16).filter(|(_, p)| legal(*p)) {
            let stage = [
                (1, 0),
                (0, 1),
                (-1, 0),
                (0, -1),
                (1, 1),
                (-1, 1),
                (1, -1),
                (-1, -1),
            ]
            .into_iter()
            .map(|(dx, dy)| Cell(p.0 + dx, p.1 + dy))
            .filter(|q| {
                *q != u.pos
                    && t.map.in_playfield(*q)
                    && t.map.walk(*q)
                    && q.d(gate) > 2
                    && free(*q)
                    && legal(*q)
                    && !t.w.bases.iter().any(|b| b.pos.d(*q) <= 4)
            })
            .min_by_key(|q| u.pos.d(*q));
            if let Some(q) = stage {
                out.push((165, Intent::Route(u, q, false)));
                used.insert(p);
                used.insert(q);
                a.occupied.insert(id);
                if idle {
                    a.events.push("miner_idle_retry");
                }
                if idle && dry {
                    a.events.push("miner_empty_retry");
                }
                a.events.push("miner_rejoin_approach");
                break;
            }
        }
        true
    }
    pub(super) fn submitted(&mut self, t: &Turn, issued: &Dispatch) {
        for (id, j) in &mut self.trips {
            if j.requested
                && let Some(Issued::March(p, false)) = issued.get(id)
            {
                j.sent = Some((*p, t.w.frame));
            }
        }
    }
}
