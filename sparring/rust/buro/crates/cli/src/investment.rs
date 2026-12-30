//! Finite delivery horizons and counterfactuals for expansion and base liquidation.
mod coast;
mod districts;
mod race;
pub(crate) mod raids;
mod transit;
pub(crate) use race::RaceOrders;
mod haul;
pub(crate) use haul::{HAUL_AUTHOR, Haul, Leg};
mod convoy;
mod errand;
mod expansion;
mod forward;
mod growth;
mod mobile;
mod recovery;
mod safety;
pub(crate) use safety::risk_at as miner_risk_at;
#[cfg(test)]
mod tests;
mod unjam;
mod unload;
use crate::{
    atlas::Field,
    combat::{Activity, Turn},
    economy::*,
    execute::{Intent, Plan},
    options::Style,
    rules::{Kind, Role, Stats},
    strategic::*,
    world::*,
};
use buro_tasks::Actor;
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy)]
pub struct Patch {
    pub trip: i32,
    pub dock: i32,
    pub loads: i32,
    pub payout: i32,
    pub opens: i32,
}
impl Patch {
    /// Serial service at one depot. No fractional trips are credited.
    pub fn income(self, workers: usize, horizon: i32) -> i64 {
        self.service(workers, horizon, 1)
    }
    fn service(self, workers: usize, horizon: i32, ports: usize) -> i64 {
        if workers == 0
            || workers > 12
            || self.trip <= 0
            || self.dock <= 0
            || self.opens < 0
            || self.payout <= 0
        {
            return 0;
        }
        let mut fleet = [self.opens; 12];
        let mut docks = [self.opens; 12];
        let mut earned = 0;
        for i in 0..self.loads.clamp(0, 128) as usize {
            let car = &mut fleet[i % workers];
            let free = &mut docks[i % ports.clamp(1, 12)];
            *free = (*free)
                .max(car.saturating_add(self.trip))
                .saturating_add(self.dock);
            if *free > horizon {
                break;
            }
            *car = *free;
            earned += i64::from(self.payout);
        }
        earned
    }
}
#[cfg(test)]
pub fn allocation(patches: &[Patch], workers: usize, horizon: i32) -> (i64, Vec<usize>) {
    allocate_fields(patches, &[], workers, horizon)
}
/// Each field has one finite stock, even when multiple docks serve it.
fn allocate_fields(
    patches: &[Patch],
    ports: &[usize],
    workers: usize,
    horizon: i32,
) -> (i64, Vec<usize>) {
    let n = workers.min(12);
    let mut best = vec![0i64; n + 1];
    let mut back = vec![vec![0; n + 1]; patches.len()];
    for (i, p) in patches.iter().enumerate() {
        let incomes = (0..=n)
            .map(|k| p.service(k, horizon, ports.get(i).copied().unwrap_or(1)))
            .collect::<Vec<_>>();
        let prev = best.clone();
        for count in 0..=n {
            for j in 1..=count {
                let gain = prev[count - j] + incomes[j];
                if gain > best[count] {
                    best[count] = gain;
                    back[i][count] = j;
                }
            }
        }
    }
    let mut left = n;
    let mut plan = vec![0; patches.len()];
    for i in (0..patches.len()).rev() {
        plan[i] = back[i][left];
        left -= plan[i];
    }
    (best[n], plan)
}
#[derive(Clone, Copy, Default)]
pub struct Window {
    pub cash: i32,
    pub income: i32,
    pub cost: i32,
    pub cadence: i32,
    pub travel: i32,
    pub deadline: i32,
    pub refund: i32,
    pub delay: i32,
    pub queue: i32,
    pub lost: i32,
    pub swing: i32,
    pub legal: bool,
    pub retained: bool,
    pub powered: bool,
}
impl Window {
    /// Compare arrival counts, not the refund or the count trained before contact.
    pub fn extra(self) -> i32 {
        if !self.legal
            || !self.retained
            || !self.powered
            || self.cost <= 0
            || self.cadence <= 0
            || self.refund <= 0
            || self.deadline <= 0
        {
            return 0;
        }
        let slots = |start: i32| {
            (self
                .deadline
                .saturating_sub(1)
                .saturating_sub(self.travel)
                .saturating_sub(start)
                / self.cadence)
                .max(0)
        };
        let funds = self.cash.saturating_add(self.income).max(0);
        let keep = (funds / self.cost).min(slots(self.queue));
        let first = self
            .delay
            .max(self.queue.saturating_add(keep.saturating_mul(self.cadence)));
        (funds.saturating_add(self.refund) / self.cost - keep)
            .min(slots(first))
            .max(0)
    }
    pub fn profitable(self) -> bool {
        self.extra().saturating_mul(self.swing) > self.lost.max(0)
    }
}
#[derive(Clone, Copy)]
pub struct MoveCase {
    pub gain: i64,
    pub lost: i64,
    pub travel: i32,
    pub deploy: i32,
    pub support: i32,
    pub intercept: i32,
    pub admitted: bool,
    pub site: bool,
    pub extension: bool,
}
impl MoveCase {
    pub fn worthwhile(self) -> bool {
        self.admitted
            && self.site
            && self.extension
            && self.gain > self.lost
            && self.travel.saturating_add(self.deploy).max(self.support) < self.intercept
    }
}
#[derive(Default)]
pub struct Investment {
    pub hub: Option<Cell>,
    pub depot_goal: Option<Cell>,
    rebalance: districts::Relocations,
    ports: Vec<usize>,
    traffic: transit::Traffic,
    race: race::Race,
    haul: haul::Log,
    recovery: recovery::Recovery,
    berth: unload::Berth,
    safety: safety::Safety,
    errands: errand::Errands,
    convoy: convoy::Convoy,
    front: forward::Front,
    pub request: Option<(u8, &'static str)>,
    reserve: expansion::Reserve,
    pub stretch: Option<Cell>,
    pub destination: Option<Cell>,
    pub imminent: bool,
    /// Bodies of enemies that have come to the base so far.
    pub raids: raids::Raids,
    pub selling: bool,
    pub desired: usize,
    growth: growth::Budget,
    mines: mobile::Mines,
    pub active: usize,
    pub conservative_cash: i32,
    pub next_field: Option<Cell>,
    pub extension_gain: i64,
    last_cash: Option<i32>,
    deposits: VecDeque<(u32, i32)>,
    miners: BTreeMap<Actor, Miner>,
    dispatch: Vec<(Cell, usize)>,
    transfer: Option<Journey>,
    cooldown: u32,
    sale: Option<(u32, Cell, i32)>,
}
struct Journey {
    actor: Option<Actor>,
    vehicle: String,
    yard: Cell,
    goal: Cell,
    until: u32,
    mobile: bool,
    issued: Option<u32>,
    coast: bool,
    returning: bool,
}
impl Journey {
    /// Bind the observed packed vehicle once. A later loss must not
    /// commandeer another vehicle of the same type on its way out.
    fn driver<'a>(&self, t: &Turn<'_, 'a>) -> Option<Object<'a>> {
        if let Some(id) = self.actor {
            return t.ids.get(id).filter(|u| u.code == self.vehicle);
        }
        t.w.units
            .iter()
            .copied()
            .filter(|u| u.code == self.vehicle && u.pos.d(self.yard) <= 16)
            .min_by_key(|u| u.pos.d(self.yard))
    }
}
#[derive(Clone, Copy)]
struct Miner {
    // A gap or a new actor must earn its own evidence of idleness.
    still_since: u32,
    cargo: i32,
    changed: u32,
    last: Option<u32>,
    last_field: Option<Cell>,
}
fn dock(o: Object) -> Cell {
    crate::knowledge::unloading_pad_stock(o.code, o.pos)
}
pub fn cells(a: Cell, b: Cell) -> i32 {
    a.d(b).isqrt()
}
fn travel(a: Cell, b: Cell, speed: i32) -> i32 {
    if speed <= 0 {
        return 100000;
    }
    point(a).distance(point(b)) / speed
}
pub(crate) fn volume(atlas: &crate::atlas::Atlas, f: Field) -> (i64, i64) {
    if let Some((ore, gems)) = atlas.bales(f.pos)
        && let Some(start) = atlas.fields.iter().find(|s| s.pos == f.pos && s.cells > 0)
    {
        let fraction =
            |n: i32| i64::from(n) * i64::from(f.cells.min(start.cells)) / i64::from(start.cells);
        (fraction(ore), fraction(gems))
    } else {
        (i64::from(f.cells - f.gems) * 6, i64::from(f.gems) * 6)
    }
}
fn patch(turn: &Turn, miner: &str, deposit: Cell, field: Field, opens: i32) -> Patch {
    let m = turn.book.get(miner, "vehicle", 0, None);
    let book = turn.book;
    let capacity = m.storage.clamp(1, 100);
    let (ore, gems) = volume(&turn.map.atlas, field);
    let unit = (ore * i64::from(book.ore) + gems * i64::from(book.gems)) / (ore + gems).max(1);
    let trip = travel(deposit, field.pos, m.speed).min(5000);
    Patch {
        trip: growth::truck_cycle(
            capacity,
            book.gather,
            trip,
            turn.policy.knobs.on("income-search") && book.teleporter(miner),
        ) - 96,
        dock: 96,
        loads: ((ore + gems) / i64::from(capacity)).clamp(0, 128) as i32,
        payout: capacity * (unit as i32),
        opens,
    }
}
fn danger(turn: &Turn, p: Cell) -> i32 {
    turn.intel
        .targets
        .iter()
        .filter(|t| t.enemy && t.danger > 0 && p.d(t.center()) < 196)
        .map(|t| price(t.stats).min(5000))
        .sum::<i32>()
}
fn safe_field(turn: &Turn, p: Cell) -> bool {
    let dist = turn.w.home.d(p);
    let near = turn.map.atlas.opposite.is_none_or(|e| dist < e.d(p) * 2);
    near && danger(turn, p) == 0
}
impl Investment {
    pub fn observe(&mut self, turn: &Turn, tasks: &mut Activity) {
        let w = turn.w;
        let alliance = crate::knowledge::yard_links_for(crate::knowledge::Faction::Alliance);
        let soviet = crate::knowledge::yard_links_for(crate::knowledge::Faction::Soviet);
        let yuri = crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri);
        self.selling = false;
        if let Some(cash) = w.cash
            && let Some(last) = self.last_cash.replace(cash)
            && cash > last
        {
            self.deposits.push_back((w.frame, (cash - last).min(5000)));
        }
        self.deposits
            .retain(|&(f, _)| w.frame.saturating_sub(f) <= 1600);
        let cash = w.cash.unwrap_or(0).clamp(0, 10000000);
        self.conservative_cash = cash;
        self.imminent = turn.intel.targets.iter().any(|t| {
            t.enemy
                && t.danger > 0
                && !t.stats.building
                && (t.center().d(w.home) < 256
                    || w.bases
                        .iter()
                        .any(|o| !TECH.contains(&o.code) && o.pos.d(t.center()) <= 81))
        }) || crate::campaign::rushing(turn);
        self.raids.observe(turn);
        self.mines.observe(turn, tasks);
        self.active = if self.mines.enabled {
            w.bases
                .iter()
                .chain(&w.units)
                .filter(|o| {
                    turn.book.has_role(o.code, Role::Miner) && turn.book.mine_crew(o.code).is_none()
                })
                .count()
                + self.mines.installed
        } else {
            w.count_codes(turn.book.codes_of_role(Role::Miner)) + w.count(&[yuri.refinery])
        };
        self.stretch = None;
        self.next_field = None;
        self.extension_gain = 0;
        // A crew mine supplies its own workers. Counting it again as a
        // two-hauler dock would raise demand faster than new mines satisfy it.
        let docks = w
            .bases
            .iter()
            .filter(|o| turn.book.kind(o.code) == Kind::Refinery && !turn.book.mine_host(o.code))
            .count();
        self.desired = if turn.map.atlas.oil_only {
            0
        } else if self.imminent {
            2
        } else {
            let base = if turn.policy.style == Style::Economy {
                6
            } else {
                4
            };
            base.max(docks.saturating_mul(2)).min(12)
        };
        self.dispatch.clear();
        self.ports.clear();
        self.hub = None;
        self.depot_goal = None;
        if let Some((start, cell, credit)) = self.sale {
            if w.bases
                .iter()
                .all(|u| u.pos != cell || turn.book.kind(u.code) != Kind::ConYard)
            {
                tasks.events.push(if cash > credit {
                    "yard_absent_cash_up"
                } else {
                    "yard_absent"
                });
                self.sale = None;
            } else if w.frame.saturating_sub(start) > 160 {
                self.sale = None;
                tasks.interrupted += 1;
                self.cooldown = w.frame + 512;
            } else {
                self.selling = true;
            }
        }
        if turn.map.atlas.fields.is_empty() || turn.book.ore <= 0 {
            // Chart retains unseen deposits. A published empty chart, however,
            // cannot leave last turn's candidates in the economic planner.
            self.reserve.live.clear();
            return;
        }
        let mines = w
            .bases
            .iter()
            .filter(|o| turn.book.kind(o.code) == Kind::Refinery)
            .copied()
            .collect::<Vec<_>>();
        let miner = if self.mines.enabled
            && w.count(&[yuri.yard]) > 0
            && w.count(&[alliance.yard, soviet.yard]) == 0
        {
            yuri.worker
        } else if w.count(&[alliance.yard, alliance.refinery, alliance.worker]) > 0 {
            alliance.worker
        } else {
            soviet.worker
        };
        let horizon = if self.imminent { 1600 } else { 4000 };
        let mut now = Vec::new();
        let mut served = Vec::new();
        let mut fields = turn
            .map
            .atlas
            .fields
            .iter()
            .copied()
            .filter(|f| f.cells >= 3)
            .collect::<Vec<_>>();
        if turn.policy.knobs.on("expansion") {
            self.reserve.update(turn, &mut fields);
        }
        self.districts(turn, &fields);
        fields.sort_by_key(|f| {
            mines
                .iter()
                .map(|&m| dock(m).d(f.pos))
                .min()
                .unwrap_or_else(|| w.home.d(f.pos))
        });
        fields.truncate(24);
        for refinery in mines
            .iter()
            .filter(|m| !self.mines.enabled || m.code != yuri.refinery)
            .take(8)
        {
            let miner = if self.mines.enabled {
                crate::knowledge::yard_links_by_refinery(refinery.code)
                    .filter(|links| links.faction != crate::knowledge::Faction::Yuri)
                    .map_or(miner, |links| links.worker)
            } else {
                miner
            };
            let gate = dock(*refinery);
            let available = fields
                .iter()
                .filter(|f| {
                    !served.contains(&f.pos)
                        && gate.d(f.pos) < 324
                        && !self.safety.unsafe_field(f.pos)
                        && danger(turn, f.pos) == 0
                })
                .max_by_key(|f| patch(turn, miner, gate, **f, 0).income(1, horizon));
            if let Some(p) = available {
                now.push(patch(turn, miner, gate, *p, 0));
                served.push(p.pos);
                self.ports.push(1);
            } else if refinery.code != yuri.refinery
                && let Some((i, &p)) = served
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| gate.d(**p) < 324)
                    .min_by_key(|(_, p)| gate.d(**p))
            {
                self.ports[i] += 1;
                if let Some(f) = fields.iter().find(|f| f.pos == p) {
                    let closer = patch(turn, miner, gate, *f, 0);
                    if closer.trip < now[i].trip {
                        now[i] = closer;
                    }
                }
            }
        }
        let workers = self.active.saturating_sub(self.mines.installed).min(12);
        let (initial, assignment) = allocate_fields(&now, &self.ports, workers, horizon);
        self.dispatch = served.iter().copied().zip(assignment).collect();
        if self.mines.enabled {
            self.mines.chart(turn, &fields, &mut served);
        }
        if self.mines.installed == 0
            && !now.is_empty()
            && workers > 1
            && initial == allocate_fields(&now, &self.ports, workers + 1, horizon).0
        {
            self.desired = workers;
        }
        let mut best = None;
        for f in fields {
            if served.contains(&f.pos)
                && (turn.policy.knobs.on("expansion") || mines.iter().any(|m| m.pos.d(f.pos) < 100))
            {
                continue;
            }
            if !safe_field(turn, f.pos) {
                continue;
            }
            let anchors = w
                .bases
                .iter()
                .filter(|&&o| turn.book.profile(o).base_normal)
                .map(|o| cells(o.pos, f.pos));
            let hops = (anchors.min().unwrap_or_else(|| cells(w.home, f.pos)) - 5).max(0) / 5;
            let refine = crate::knowledge::yard_links_by_worker(miner)
                .map_or(soviet.refinery, |links| links.refinery);
            let cost = turn.book.get(refine, "building", 0, None);
            let delay = turn.book.duration(cost, 1).unwrap_or(1242) + turn.book.builds + 320 * hops;
            let sum = if miner == yuri.worker {
                let range = (turn.book.mines.short_scan / 2).max(1);
                let Some((payload, period)) = turn.book.mine_cycle(range) else {
                    continue;
                };
                let (ore, gems) = volume(&turn.map.atlas, f);
                let batches = i64::from((horizon - delay).max(0) / period)
                    .min((ore + gems) / i64::from(payload));
                initial + batches * i64::from(mobile::payload_value(turn, f, payload))
            } else {
                let expansion = patch(turn, miner, f.pos, f, delay);
                let mut candidate = now.clone();
                candidate.push(expansion);
                allocate_fields(
                    &candidate,
                    &self.ports,
                    workers + usize::from(cost.free_unit),
                    horizon,
                )
                .0
            };
            let gain = sum - initial - i64::from(cost.price + 150 * hops);
            let value = turn
                .intel
                .directive
                .position
                .expansion(f.pos, gain - i64::from(cells(w.home, f.pos) * 12));
            if best.is_none_or(|(score, _, _)| value > score) {
                best = Some((value, f.pos, gain));
            }
        }
        if let Some((_, p, delta)) = best {
            self.next_field = Some(p);
            self.extension_gain = delta;
            if delta >= 0 || self.active < 2 {
                self.stretch = Some(p);
            }
        }
    }

    fn distribute<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = turn.w;
        let alliance = crate::knowledge::yard_links_for(crate::knowledge::Faction::Alliance);
        let soviet = crate::knowledge::yard_links_for(crate::knowledge::Faction::Soviet);
        let yuri = crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri);
        let admitted = self.berth.sample(turn);
        self.miners.retain(|id, _| turn.ids.get(*id).is_some());
        let mut unfilled = self.dispatch.clone();
        let mut used = std::collections::BTreeSet::new();
        for (&id, &u) in &turn.ids.units {
            if u.code != alliance.worker && u.code != soviet.worker {
                continue;
            }
            let Some(cargo) = num(u.raw, "cargo") else {
                continue;
            };
            let s = turn.book.profile(u);
            let cap = s.storage;
            if !(1..=100).contains(&cap) || !(0..=cap).contains(&cargo) {
                continue;
            }
            let car = self.miners.entry(id).or_insert(Miner {
                still_since: w.frame,
                cargo,
                changed: w.frame,
                last: None,
                last_field: None,
            });
            if cargo > 0
                && let Some((_, count)) = unfilled
                    .iter_mut()
                    .filter(|(_, n)| *n > 0)
                    .min_by_key(|(p, _)| u.pos.d(*p))
            {
                *count -= 1;
            }
            if turn.ids.elapsed != 16
                || turn.ids.previous.get(&id).is_none_or(|p| p.0 != u.pos)
                || car.cargo != cargo
                || tasks.occupied.contains(&id)
            {
                car.still_since = w.frame;
            }
            let first_full = car.cargo > 0 && car.cargo < cap && cargo == cap;
            if car.cargo != cargo {
                if car.cargo > 0 && cargo == 0 {
                    tasks.events.push("miner_emptied");
                    car.last_field = None;
                }
                car.cargo = cargo;
                car.changed = w.frame;
            }
            if car.last.is_some_and(|t| w.frame.saturating_sub(t) < 160)
                || tasks.occupied.contains(&id)
            {
                continue;
            }
            let seen = *car;
            if self.unjam(turn, out, id, &seen, &mut used) {
                tasks.events.push("miner_unjam");
                tasks.occupied.insert(id);
                if let Some(car) = self.miners.get_mut(&id) {
                    car.last = Some(w.frame);
                }
                continue;
            }
            if self.send_out(turn, tasks, out, id, &seen, &mut used) {
                tasks.occupied.insert(id);
                if let Some(car) = self.miners.get_mut(&id) {
                    car.last = Some(w.frame);
                }
                continue;
            }
            let Some(car) = self.miners.get_mut(&id) else {
                continue;
            };
            if self.safety.rejoin(turn, tasks, out, id, car, &mut used) {
                continue;
            }
            let nearest = w
                .bases
                .iter()
                .filter(|o| turn.book.kind(o.code) == Kind::Refinery && o.code != yuri.refinery)
                .min_by_key(|o| u.pos.d(dock(**o)));
            let Some(&home) = nearest else {
                continue;
            };
            let elapsed = w.frame.saturating_sub(car.changed);
            if cargo > 0 {
                if first_full
                    && admitted == Some(id)
                    && !self.imminent
                    && self.recovery.lock.is_none()
                {
                    out.push((194, Intent::Interact(u, "enter", home)));
                    tasks.occupied.insert(id);
                    tasks.events.push("miner_first_full");
                    continue;
                }
                // A move_target is not a refinery unload. Use dedicated entry only with the capability.
                let urgent = w.cash.is_some_and(|c| c < 180)
                    && list(w.view, "production")
                        .iter()
                        .any(|q| q["state"] == "building");
                let forced = (elapsed > 192 && cargo * 3 >= cap * 2
                    || urgent && elapsed > 64 && cargo * 2 >= cap)
                    && u.pos.d(dock(home)) > 9
                    && u.can("enter");
                if forced
                    && turn.policy.experimental_entry
                    && admitted == Some(id)
                    && danger(turn, home.pos) == 0
                    && w.surplus.is_some_and(|p| p >= 0)
                    && cargo < cap
                    && w.count_codes(turn.book.codes_of_role(Role::Miner)) == 1
                    && w.count_codes(turn.book.codes_of_kind(Kind::Refinery)) == 1
                    && home.category == "building"
                    && w.frame > 2800
                    && turn.map.visible(home.pos)
                    && w.units
                        .iter()
                        .all(|other| other.id == u.id || other.pos.d(dock(home)) > 16)
                    && turn.book.free_unit(home.code) == Some(u.code)
                {
                    out.push((194, Intent::Interact(u, "enter", home)));
                    tasks.events.push("miner_return_attempt");
                }
                continue;
            }
            if elapsed < 64 || w.frame % 64 >= 16 {
                continue;
            }
            let requested = unfilled
                .iter()
                .filter(|(_, n)| *n > 0)
                .min_by_key(|(p, _)| u.pos.d(*p))
                .map(|v| v.0);
            let best = w
                .actions(u)
                .filter(|a| a["kind"] == "harvest")
                .filter_map(|a| {
                    let p = Cell::at(a)?;
                    let rich = w.ore_at(p)?;
                    let value = if rich { turn.book.gems } else { turn.book.ore };
                    let blocked = used.contains(&p)
                        || self.safety.unsafe_field(p)
                        || danger(turn, p) > 0
                        || turn.intel.knowledge.avoid(u.pos, p);
                    if blocked {
                        return None;
                    }
                    let d = travel(u.pos, p, s.speed) + travel(p, dock(home), s.speed);
                    let bonus = if requested.is_some_and(|q| q.d(p) <= 49) {
                        200
                    } else {
                        0
                    };
                    let gain = value * 10000 / (d + cap * turn.book.gather + 96).max(1);
                    Some((gain + bonus, p, a))
                })
                .max_by_key(|v| v.0);
            if let Some((_, p, a)) = best
                && (car.last_field != Some(p) || elapsed >= 480)
                && (u.pos.d(p) > 2 || elapsed >= 192 || w.ore_at(p) == Some(true))
            {
                out.push((153, Intent::Offered(a)));
                used.insert(p);
                if let Some((_, n)) = unfilled.iter_mut().find(|(q, n)| *n > 0 && q.d(p) <= 49) {
                    *n -= 1;
                }
                tasks.events.push("miner_dispatch_attempt");
            }
        }
    }
    fn consider_sale<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = turn.w;
        if w.frame < 3000
            || self.imminent
            || turn.policy.knobs.on("expansion")
                && (self.request.is_some() || w.count(crate::knowledge::MCV_CODES) == 0)
            || w.frame < self.cooldown
            || self.sale.is_some()
            || self.transfer.is_some()
            || w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) != 1
            || w.count_codes(turn.book.codes_of_kind(Kind::Factory)) == 0
            || w.count(TANK) < 3
            || turn.policy.style == Style::Economy
            || w.surplus.is_none_or(|p| p < 0)
        {
            return;
        }
        let Some(&yard) = w
            .bases
            .iter()
            .find(|b| turn.book.kind(b.code) == Kind::ConYard)
        else {
            return;
        };
        let Some(sell) = w.actions(yard).find(|a| a["kind"] == "sell") else {
            return;
        };
        let Some(refund) = turn.book.refund(turn.book.profile(yard)) else {
            return;
        };
        if w.bases
            .iter()
            .any(|b| crate::knowledge::contains_code(crate::knowledge::CodeSet::NoSale, b.code))
        {
            return;
        }
        let kept = w
            .bases
            .iter()
            .filter(|&&o| {
                o.id != yard.id
                    && turn.book.known(o.code)
                    && turn.book.profile(o).critical
                    && !TECH.contains(&o.code)
                    && o.hp.unwrap_or(0) >= 55
            })
            .count();
        if kept < 3
            || w.count_codes(turn.book.codes_of_kind(Kind::Power)) == 0
            || list(w.view, "production")
                .iter()
                .any(|q| q["category"] == "building")
        {
            return;
        }
        let enemy_moving_mcv = turn.policy.knobs.on("opening-mcv")
            && w.frame < 4500
            && turn
                .intel
                .targets
                .iter()
                .any(|t| t.enemy && turn.book.yard_for(t.object.code).is_some());
        let Some(target) = turn
            .intel
            .targets
            .iter()
            .filter(|t| {
                t.enemy
                    && (matches!(turn.book.kind(t.object.code), Kind::Factory | Kind::ConYard)
                        || (enemy_moving_mcv && turn.book.yard_for(t.object.code).is_some()))
            })
            .min_by_key(|t| w.home.d(t.center()))
        else {
            return;
        };
        let Some(&factory) = w
            .bases
            .iter()
            .filter(|o| turn.book.kind(o.code) == Kind::Factory)
            .min_by_key(|o| o.pos.d(target.center()))
        else {
            return;
        };
        let Some(code) = w
            .offers
            .iter()
            .find(|a| {
                a["kind"] == "produce"
                    && a["category"] == "vehicle"
                    && crate::knowledge::FACTION_TANKS.contains(&text(a, "type"))
            })
            .map(|a| text(a, "type"))
        else {
            return;
        };
        let s = turn.book.get(code, "vehicle", 0, None);
        if turn.book.requires(code, yard.code)
            || s.price <= 0
            || (!enemy_moving_mcv && (s.hit(&target.stats).damage == 0 || w.count(&[code]) < 2))
        {
            return;
        }
        let Some(cadence) = turn.book.duration(s, w.count(&[factory.code])) else {
            return;
        };
        let trip = travel(factory.pos, target.center(), s.speed) * 5 / 4;
        if trip > 900 {
            return;
        }
        let own: i32 = w
            .units
            .iter()
            .filter(|o| TANK.contains(&o.code) && o.pos.d(target.center()) <= 400)
            .map(|o| o.hp.unwrap_or(0))
            .sum();
        let enemy: i32 = turn
            .intel
            .targets
            .iter()
            .filter(|t| t.enemy && t.danger > 0 && t.center().d(target.center()) < 256)
            .map(|t| t.stats.hit(&s).damage.min(400))
            .sum();
        if !enemy_moving_mcv && (own < 200 || enemy > own || enemy == 0) {
            return;
        }
        let horizon = if turn.policy.style == Style::Pressure {
            1800
        } else {
            1350
        };
        let income = self.deposits.iter().map(|v| v.1).sum::<i32>().min(10000) * horizon / 1600;
        let window = Window {
            cash: self.conservative_cash,
            income,
            cost: s.price,
            cadence,
            travel: trip,
            deadline: horizon,
            refund,
            delay: turn.book.builds.max(54),
            queue: 0,
            lost: if w.count(crate::knowledge::REPAIR_CODES) > 0 {
                850
            } else {
                1400
            },
            swing: (s.price * 2).min(target.value),
            legal: true,
            retained: kept >= 3,
            powered: w
                .surplus
                .is_some_and(|p| p - output(turn.book.profile(yard), yard) >= 0),
        };
        tasks.opportunities += 1;
        if window.profitable() && self.conservative_cash < s.price {
            tasks.events.push("yard_sale_window");
            out.push((230, Intent::Offered(sell)));
            self.selling = true;
        }
    }

    fn stage<'a>(&mut self, turn: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = turn.w;
        self.destination = None;
        let existing = w
            .bases
            .iter()
            .find(|o| {
                turn.book.kind(o.code) == Kind::ConYard
                    && self.transfer.as_ref().is_none_or(|j| j.yard == o.pos)
            })
            .copied();
        let mobile = match &self.transfer {
            Some(j) => j.driver(turn),
            None => w
                .units
                .iter()
                .find(|o| turn.book.yard_for(o.code).is_some())
                .copied(),
        };
        if w.frame < 96
            && self.transfer.is_none()
            && existing.is_none()
            && let Some(goal) = (match turn.intel.directive.opening {
                crate::campaign::Opening::ForwardIndustry => {
                    turn.map.atlas.heart.map(|(_, pad)| pad)
                }
                _ => turn.map.atlas.camp,
            })
            && let Some(u) = mobile
            && u.pos.d(goal) > 4
        {
            self.transfer = Some(Journey {
                actor: Some(turn.ids.id(u)),
                vehicle: u.code.to_owned(),
                yard: u.pos,
                goal,
                until: w.frame + 1200 + u.pos.d(goal).isqrt() as u32 * 40,
                mobile: true,
                issued: None,
                coast: true,
                returning: false,
            });
            tasks.events.push("camp_march");
        }
        // With expansion enabled, only the escorted race may pack the
        // sole yard. A rejected legacy bid would otherwise start cooldown.
        let center_gem_opening = turn.policy.knobs.on("opening-mcv")
            && (mobile.is_some() || !turn.policy.knobs.on("expansion"))
            && turn.policy.redeploy == Some(true)
            && w.count_codes(turn.book.codes_of_kind(Kind::Factory)) > 0
            && w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) == 1
            && w.count(TANK) >= 1
            && w.frame < 4800
            && turn
                .map
                .atlas
                .fields
                .iter()
                .any(|f| f.gems >= 16 && w.home.d(f.pos) > 196);
        if self.transfer.is_none()
            && (!turn.policy.knobs.on("expansion") || center_gem_opening)
            && w.frame >= self.cooldown
            && !self.imminent
            && !self.selling
            && w.frame % 128 < 16
        {
            let enemy_at_center = |pos: Cell| {
                turn.intel.targets.iter().any(|t| {
                    t.enemy
                        && (turn.book.kind(t.object.code) == Kind::ConYard
                            || turn.book.yard_for(t.object.code).is_some())
                        && t.center().d(pos) <= 400
                })
            };
            let Some(ore) = turn
                .map
                .atlas
                .fields
                .iter()
                .filter(|f| {
                    f.gems >= 16
                        && w.home.d(f.pos) > 196
                        && (safe_field(turn, f.pos)
                            || (center_gem_opening && enemy_at_center(f.pos) && w.count(TANK) >= 2))
                })
                .max_by_key(|f| {
                    turn.intel
                        .directive
                        .position
                        .expansion(f.pos, i64::from(f.gems * 6 - cells(w.home, f.pos)))
                })
            else {
                return;
            };
            let at_start = w.frame == 0 && mobile.is_some() && existing.is_none();
            let extra = mobile.is_some() && existing.is_some();
            if !extra
                && !at_start
                && !center_gem_opening
                && (w.frame < 3300
                    || w.count_codes(turn.book.codes_of_kind(Kind::Factory)) == 0
                    || w.count(TANK) < 3
                    || w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) != 1
                    || turn.policy.redeploy != Some(true)
                    || self.active < 2
                    || w.cash.unwrap_or(0) < 2100
                    || list(w.view, "production")
                        .iter()
                        .any(|q| q["category"] == "building" || q["category"] == "defense"))
            {
                return;
            }
            if !extra
                && !at_start
                && center_gem_opening
                && (self.active < 1
                    || w.cash.unwrap_or(0) < 900
                    || list(w.view, "production")
                        .iter()
                        .any(|q| q["category"] == "building" || q["category"] == "defense"))
            {
                return;
            }
            if at_start && turn.policy.style != Style::Control {
                return;
            }
            if !at_start
                && !extra
                && w.bases
                    .iter()
                    .any(|&o| turn.book.profile(o).base_normal && o.pos.d(ore.pos) < 169)
            {
                return;
            }
            if !at_start && !extra && turn.policy.style == Style::Pressure {
                return;
            }
            if w.count(crate::knowledge::MCV_CODES) > 1 {
                return;
            }
            let Some(base) = mobile.or(existing) else {
                return;
            };
            let Some(&(yard, _, _, mcv)) = REBUILD
                .iter()
                .find(|&&(y, _, _, m)| y == base.code || m == base.code)
            else {
                return;
            };
            let s = turn.book.get(yard, "building", 0, None);
            let vehicle = turn.book.get(mcv, "vehicle", 0, None);
            if !turn.book.known(yard) || !turn.book.known(mcv) || vehicle.speed == 0 {
                return;
            }
            let Some(goal) = turn.map.landing(w, ore.pos, s.footprint, base.pos) else {
                return;
            };
            let trip = travel(base.pos, goal, vehicle.speed) * 5 / 4;
            let hostile = turn
                .intel
                .targets
                .iter()
                .filter(|t| t.enemy && t.danger > 0)
                .map(|t| travel(t.center(), goal, t.stats.speed))
                .min()
                .unwrap_or(5000);
            let support = if at_start {
                0
            } else {
                w.units
                    .iter()
                    .filter(|u| TANK.contains(&u.code))
                    .map(|&u| travel(u.pos, goal, turn.book.profile(u).speed))
                    .min()
                    .unwrap_or(5000)
            };
            let bonus =
                (turn.book.gems - turn.book.ore).max(0) as i64 * i64::from((ore.gems * 3).min(160));
            let cost = if extra {
                350
            } else if at_start {
                900 + trip * 2
            } else {
                1500 + trip
            };
            let case = MoveCase {
                gain: bonus,
                lost: i64::from(cost),
                travel: trip,
                deploy: turn.book.builds * 2 + 96,
                support,
                intercept: hostile,
                admitted: mobile.is_some() || w.actions(base).any(|a| a["kind"] == "undeploy"),
                site: true,
                extension: true,
            };
            tasks.opportunities += 1;
            if case.worthwhile() {
                self.transfer = Some(Journey {
                    actor: mobile.map(|u| turn.ids.id(u)),
                    vehicle: mcv.to_owned(),
                    yard: base.pos,
                    goal,
                    until: w.frame + (trip as u32 * 2 + 800).min(4000),
                    mobile: mobile.is_some(),
                    issued: None,
                    coast: false,
                    returning: false,
                });
                tasks.events.push("mcv_transfer");
            }
        }
        let Some(j) = self.transfer.as_mut() else {
            return;
        };
        if convoy::enabled(turn)
            && let Some(u) = mobile
        {
            self.convoy
                .update(w.frame, turn.ids.id(u), u.pos, j.goal, &mut j.until);
        }
        let first = self.race.moving;
        if first {
            self.destination = Some(j.goal);
        }
        let returning = j.returning;
        if w.frame >= j.until
            || !returning
                && (!first
                    && (!turn.policy.knobs.on("expansion") || mobile.is_none() && !j.mobile)
                    && (danger(turn, j.goal) > 0 || self.imminent)
                    || !first
                        && turn.policy.knobs.on("expansion")
                        && !j.coast
                        && (w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) == 0
                            || !j.mobile
                                && mobile.is_none()
                                && existing.is_some()
                                && w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) <= 1)
                    || (j.coast || first)
                        && !j.mobile
                        && mobile.is_none()
                        && existing.is_none()
                        && j.issued.is_some_and(|f| w.frame.saturating_sub(f) >= 128))
        {
            self.transfer = None;
            if first {
                self.race.finish(w.frame, false);
                self.destination = None;
            }
            self.cooldown = w.frame + 1280;
            tasks.interrupted += 1;
            tasks.events.push("mcv_abort");
            return;
        }
        if let Some(u) = mobile {
            let actor = turn.ids.id(u);
            j.mobile = true;
            j.actor = Some(actor);
            tasks.occupied.insert(actor);
            if j.coast
                && !j.returning
                && !first
                && crate::campaign::guard::stop_march(turn, u, j.goal)
            {
                j.goal = u.pos;
                tasks.events.push("camp_contact");
            }
            if !j.returning && w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) == 0 {
                self.destination = Some(j.goal);
            }
            if tasks.deploying.turning(actor) {
                return;
            }
            if u.pos.d(j.goal) <= 4 {
                tasks.deploying.reserve(actor, u.pos);
                if let Some(a) = w.actions(u).find(|a| a["kind"] == "deploy") {
                    out.push((255, Intent::Offered(a)));
                } else if let Some(yard) = turn.book.yard_for(u.code)
                    && crate::construction::clearing(
                        turn,
                        u,
                        crate::construction::shape(turn, yard),
                        tasks,
                        out,
                    )
                    && w.frame % 128 < 80
                {
                    return;
                } else if w.frame % 96 < 16
                    && let Some(yard) = turn.book.yard_for(u.code)
                    && let Some(a) =
                        turn.map
                            .deploy_move(w, u, crate::construction::shape(turn, yard))
                {
                    out.push((245, Intent::Offered(a)));
                }
            } else {
                self.traffic.drive(turn, u, j.goal, 249, tasks, out);
            }
            if !first
                && !j.returning
                && w.frame % 128 < 16
                && (!convoy::enabled(turn) || turn.intel.directive.operation.required == 0)
                && let Some(guard) = w
                    .units
                    .iter()
                    .filter(|u| {
                        TANK.contains(&u.code)
                            && u.can("guard_target")
                            && !tasks.occupied.contains(&turn.ids.id(**u))
                    })
                    .min_by_key(|o| o.pos.d(u.pos))
            {
                tasks.occupied.insert(turn.ids.id(*guard));
                out.push((185, Intent::Interact(*guard, "guard_target", u)));
            }
        } else if j.mobile {
            let arrived = w.bases.iter().any(|b| {
                turn.book.kind(b.code) == Kind::ConYard
                    && b.pos.d(j.goal) <= 16
                    && (!first || self.race.matches_yard(turn, *b))
            });
            if first {
                if arrived && self.race.depleted(turn) {
                    self.race.cancel();
                } else {
                    self.race.finish(w.frame, arrived);
                }
                self.destination = None;
            }
            if arrived {
                tasks.verified += 1;
                tasks.events.push(if j.returning {
                    "mcv_returned"
                } else {
                    "mcv_redeployed"
                });
            } else {
                tasks.interrupted += 1;
                tasks.events.push("mcv_lost");
            }
            self.transfer = None;
            self.convoy.escort = None;
            self.reserve.planned = None;
            self.cooldown = w
                .frame
                .saturating_add(if convoy::enabled(turn) { 640 } else { 1600 });
        } else if !j.returning
            && let Some(b) = existing
            && b.pos == j.yard
            && j.issued.is_none_or(|f| w.frame - f >= 192)
            && let Some(a) = w.actions(b).find(|a| a["kind"] == "undeploy")
        {
            if first && j.issued.is_some() {
                // No observed pack after an accepted order. Any further
                // attempt must pass a new, live escort check.
                self.release_pack(w.frame);
                return;
            }
            // The packed vehicle cannot deploy while infected. Keep this
            // journey pending until the exit clears or its deadline expires.
            let vehicle = turn.book.get(&j.vehicle, "vehicle", 0, None);
            let (width, height) = forward::landing_shape(turn, b.code);
            let shift = i32::from(width > 2 || height > 2);
            let exit = point(Cell(b.pos.0 + shift, b.pos.1 + shift));
            if turn.intel.targets.iter().any(|e| {
                e.enemy
                    && e.stats.can_parasite(&vehicle)
                    && e.stats.selected(&vehicle).is_some_and(|weapon| {
                        exit.distance(point(e.center()))
                            <= weapon.range + e.stats.speed * (turn.book.builds + 48)
                    })
            }) {
                tasks.deploying.claim_fold(b.pos);
                tasks.events.push("mcv_wait_parasite");
                return;
            }
            if !tasks.deploying.request_transfer(b.pos) {
                return;
            }
            let priority = if tasks.deploying.urgent(b.pos) {
                255
            } else {
                251
            };
            out.push((priority, Intent::Offered(a)));
            if w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) <= 1 {
                self.destination = Some(j.goal);
            }
        }
    }
    fn release_pack(&mut self, now: u32) {
        self.withdraw_relocation(now);
        self.race.moving = false;
        self.transfer = None;
        self.destination = None;
    }
    fn guard_rush(&mut self, turn: &Turn<'_, '_>, tasks: &mut Activity) {
        if !crate::campaign::rushing(turn) {
            return;
        }
        let w = turn.w;
        let now = w.frame;
        let race_active = self.race.committed();
        if race_active {
            self.race.cancel();
            self.destination = None;
            self.convoy.reset();
            self.reserve.planned = None;
            self.cooldown = now.saturating_add(1600);
            tasks.interrupted += 1;
            tasks.events.push("field_race_abort");
            if let Some(j) = self.transfer.take() {
                let mcv = w.units.iter().find(|u| {
                    turn.book.yard_for(u.code).is_some()
                        && (u.code == j.vehicle || u.pos.d(j.yard) <= 64)
                });
                if let Some(u) =
                    mcv.filter(|_| w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) == 0)
                {
                    self.transfer = Some(Journey {
                        actor: Some(turn.ids.id(*u)),
                        vehicle: j.vehicle,
                        yard: j.yard,
                        goal: j.yard,
                        until: now.saturating_add(2000),
                        mobile: true,
                        issued: None,
                        coast: false,
                        returning: true,
                    });
                    tasks.events.push("mcv_return");
                }
            }
        }
        if w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) == 0
            && self.transfer.is_none()
            && let Some(u) = w
                .units
                .iter()
                .find(|u| turn.book.yard_for(u.code).is_some())
        {
            self.transfer = Some(Journey {
                actor: Some(turn.ids.id(*u)),
                vehicle: u.code.to_owned(),
                yard: w.home,
                goal: w.home,
                until: now.saturating_add(2000),
                mobile: true,
                issued: None,
                coast: false,
                returning: true,
            });
            self.destination = None;
            self.cooldown = now.saturating_add(1600);
            tasks.events.push("mcv_return");
        }
    }

    pub fn prepare<'a>(
        &mut self,
        turn: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        production: &crate::production::Production,
        nav: &mut crate::navigation::Navigation,
    ) {
        self.growth = Default::default();
        self.guard_rush(turn, tasks);
        self.recheck_relocation(turn, tasks);
        self.recovery.plan(turn, tasks, out, production);
        self.race.staging = false;
        if self.recovery.lock.is_none() {
            self.plan_race(turn, tasks, nav);
            self.propose_relocation(turn, tasks, production, nav);
        }
    }

    pub fn plan<'a>(
        &mut self,
        turn: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        production: &crate::production::Production,
        nav: &mut crate::navigation::Navigation,
    ) {
        if self.recovery.lock.is_none() {
            if self.race.staging && !self.can_stage(turn, tasks) {
                self.withdraw_relocation(turn.w.frame);
                self.race.staging = false;
                tasks.race = None;
            }
            if self.race.committed() {
                self.request = None;
                self.release_fund();
            } else {
                self.expand(turn, tasks, production, nav);
                self.plan_coast(turn, tasks);
            }
        } else {
            self.request = None;
            self.convoy.reset();
            self.release_fund();
            self.destination = None;
        }
        if !self.race.moving {
            self.protect(turn, tasks, out, production, nav);
        }
        self.safety.plan(turn, tasks, out);
        self.mobile_fields(turn, tasks, out, nav, production);
        self.rebalance_mines(turn, tasks, out, nav);
        self.redirect(turn, tasks, out, nav);
        self.distribute(turn, tasks, out);
        if self.recovery.lock.is_none() {
            if !self.race.staging {
                self.stage(turn, tasks, out);
            }
            if !self.race.committed() {
                self.consider_sale(turn, tasks, out);
            }
            self.review_income(turn, tasks, production);
        }
        self.track_haul(turn, tasks);
    }
    pub fn recovering(&self) -> Option<&'static str> {
        self.recovery.lock
    }
    pub fn restoration(&self) -> Option<&serde_json::Value> {
        self.recovery.report.as_ref()
    }

    pub fn submitted(
        &mut self,
        turn: &Turn,
        tasks: &Activity,
        orders: &[String],
        dispatch: &crate::execute::Dispatch,
    ) {
        self.safety.submitted(turn, dispatch);
        self.record_haul(turn, tasks, dispatch);
        self.mines.receipts(turn, orders);
        self.recovery.submitted(turn, orders);
        self.record_front(turn, dispatch);
        self.record_delivery(turn, orders);
        let w = turn.w;
        for &b in &w.bases {
            if turn.book.kind(b.code) != Kind::ConYard {
                continue;
            }
            for a in w
                .actions(b)
                .filter(|a| orders.iter().any(|s| a["id"] == *s))
            {
                if a["kind"] == "sell" && self.selling {
                    self.sale = Some((w.frame, b.pos, self.conservative_cash));
                }
                if a["kind"] == "undeploy"
                    && let Some(j) = &mut self.transfer
                    && !j.mobile
                    && j.yard == b.pos
                {
                    if tasks.deploying.departing(b.pos) {
                        j.issued = Some(w.frame);
                    } else if tasks.deploying.fold_reserved(b.pos) {
                        // A local retry won the budget while an older trip
                        // was waiting for confirmation. It owns the new car.
                        self.release_pack(w.frame);
                        self.convoy.reset();
                        self.reserve.planned = None;
                    }
                }
            }
        }
        if self.race.moving
            && self
                .transfer
                .as_ref()
                .is_some_and(|j| !j.mobile && j.issued.is_none())
        {
            // A parasite guard or the action limit can suppress undeploy.
            self.release_pack(w.frame);
        }
        for (&id, &u) in &turn.ids.units {
            if let Some(m) = self.miners.get_mut(&id) {
                if let Some(a) = w
                    .actions(u)
                    .find(|a| a["kind"] == "harvest" && orders.iter().any(|s| a["id"] == *s))
                {
                    m.last = Some(w.frame);
                    m.last_field = Cell::at(a);
                } else if orders.iter().any(|s| {
                    s.starts_with("r:")
                        && matches!(s.split(':').nth(2), Some("enter" | "march" | "march_path"))
                        && s.split(':').nth(3) == Some(u.id)
                }) {
                    m.last = Some(w.frame);
                }
            }
        }
    }
}
