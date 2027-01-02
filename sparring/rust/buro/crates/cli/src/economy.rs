use crate::{
    combat::Turn,
    investment::Investment,
    options::Style,
    params::P,
    rules::{Book, Kind, Role},
    strategic::point,
};
use crate::{
    execute::{Intent::Offered, Plan},
    world::*,
};

mod armor;
mod clinic;
mod counter;
mod district;
pub(crate) mod engine;
mod field;
pub(crate) mod flak;
mod focus;
mod frugal;
mod grid;
pub(crate) mod harbour;
mod industry;
mod insurance;
mod kennel;
mod lifeline;
mod liquidate;
mod muster;
mod nominations;
pub(crate) mod specialist;
pub(crate) use armor::{believed, stops_tanks};
pub(crate) use engine::{Reply, exposed, flood, response};
pub(crate) use frugal::{calm, remote};
pub(crate) use muster::{WaveGoal, wave_opposition};
mod schedule;
pub(crate) mod site;
mod yuri;

/// Both the escort planner and the scheduler must agree whether a
/// committed field interceptor can substitute for the conventional car.
fn counter_enabled(t: &Turn) -> bool {
    !t.policy.megawealth()
        && !t.book.uses_price_priors()
        && [
            "economy",
            "production-search",
            "field-intercept",
            "field-caution",
            "counter-orders",
            "specials",
        ]
        .into_iter()
        .all(|key| t.policy.knobs.on(key))
}

/// One assessment per decision. The same immutable bids govern nomination,
/// admission and scarcity pricing. A new Activity drops these caches before
/// the next observation, including a captured or lost production facility.
#[derive(Default)]
pub(crate) struct Assessment {
    pickets: std::cell::OnceCell<crate::outpost::fortify::Pickets>,
    airspace: std::cell::OnceCell<crate::airsea::Airspace>,
    air_threat: std::cell::OnceCell<bool>,
    armor: std::cell::OnceCell<armor::Gap>,
    escort: std::cell::OnceCell<kennel::Escort>,
    field: std::cell::OnceCell<field::Alert>,
    fleet: std::cell::OnceCell<harbour::Fleet>,
    shore: std::cell::OnceCell<harbour::Shore>,
    /// Walkable claims and the current pilot's request, before any bids.
    pub(crate) oil_jobs: usize,
    pub(crate) home_oil: std::cell::OnceCell<Option<Cell>>,
    /// Acquired sites available for production or placement this turn.
    pub(crate) acquired: Vec<Cell>,
    bids: std::cell::OnceCell<Option<nominations::Procurement>>,
}

impl Assessment {
    pub(crate) fn pickets(&self, t: &Turn) -> &crate::outpost::fortify::Pickets {
        self.pickets
            .get_or_init(|| crate::outpost::fortify::Pickets::read(t))
    }

    /// A ready post promised to the home line must reach placement
    /// before the next transport unloads, even without a live shot.
    pub(crate) fn home_post(&self, t: &Turn, code: &str) -> bool {
        self.pickets(t).urgent(t, code)
            || crate::outpost::fortify::emplacement(t, code) && self.exposed_beach(t).is_some()
    }

    pub(crate) fn anti_air_gap(t: &Turn) -> bool {
        t.policy.knobs.on("lanchester-power")
            && t.intel.directive.operation.prediction.deficits.anti_air_gap > 400
    }

    pub(crate) fn air_threat(&self, t: &Turn) -> bool {
        *self.air_threat.get_or_init(|| {
            t.intel.directive.counter == crate::memory::Strategy::Air
                || flak::ships(t) > 0
                || t.intel.targets.iter().any(|e| {
                    e.enemy
                        && e.stats.air
                        && flak::raider(&e.stats, flak::strict(t))
                        && !crate::knowledge::transient(e.object.code)
                })
        })
    }

    fn airspace(&self, t: &Turn) -> &crate::airsea::Airspace {
        self.airspace
            .get_or_init(|| crate::airsea::Airspace::assess(t))
    }

    fn bids(&self, t: &Turn, m: &Investment) -> Option<&nominations::Procurement> {
        self.bids
            .get_or_init(|| {
                if yuri::land(t) {
                    return (!m.selling && m.recovering().is_none())
                        .then(|| yuri::procurement(t, m, self));
                }
                harbour::purchases(t, m, self)
            })
            .as_ref()
    }

    fn requests(&self, t: &Turn, m: &Investment) -> Vec<(u8, String)> {
        if m.selling {
            return vec![];
        }
        match self.bids(t, m) {
            Some(bids) => bids.requests(),
            None => harbour::requests(t, m, self),
        }
    }

    fn weight(&self, t: &Turn, m: &Investment, code: &str) -> Option<i32> {
        match self.bids(t, m) {
            Some(bids) => bids.weight(code),
            None => harbour::weight(t, m, self, code),
        }
    }
}

pub const YARD: &[&str] = crate::knowledge::YARD_CODES;
pub const POWER: &[&str] = crate::knowledge::ECONOMY_POWER_CODES;
pub const REFINERY: &[&str] = crate::knowledge::REFINERY_CODES;
pub const MINER: &[&str] = crate::knowledge::WORKER_CODES;
pub const FACTORY: &[&str] = crate::knowledge::FACTORY_CODES;
pub const BARRACKS: &[&str] = crate::knowledge::BARRACKS_CODES;
pub const TANK: &[&str] = crate::knowledge::TANK_CODES;
pub const SCOUT: &[&str] = crate::knowledge::SCOUT_CODES;
pub const TECH: &[&str] = crate::knowledge::TECH_CODES;

/// A mode ban rules out a future purchase. A real offer takes precedence
/// over the catalog. Neither an absent offer nor a busy lane proves a ban.
fn in_tree(t: &Turn, product: &str) -> bool {
    t.book.technology_access(product) != Some(false)
        || t.w
            .offers
            .iter()
            .any(|a| a["kind"] == "produce" && a["type"] == product)
}

/// Borrow a catalog kind as legacy code-name candidates.
fn kind_codes(book: &Book, kind: Kind) -> Vec<&str> {
    book.codes_of_kind(kind)
        .iter()
        .map(String::as_str)
        .collect()
}
/// Borrow a catalog role as legacy code-name candidates.
fn role_codes(book: &Book, role: Role) -> Vec<&str> {
    book.codes_of_role(role)
        .iter()
        .map(String::as_str)
        .collect()
}
fn count_kind(w: &World, book: &Book, kind: Kind) -> usize {
    w.count_codes(book.codes_of_kind(kind))
}

/// A stopped mobile mine normally needs a replacement after its relocation
/// grace. With no ore to find it still satisfies PROC for as long as it lives.
fn parked_proc(t: &Turn) -> bool {
    let yuri = crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri);
    t.map.atlas.oil_only
        && t.policy.knobs.on("slave-mining")
        && t.book.mines.alternate
        && t.book.mine_host(yuri.refinery)
        && t.w
            .units
            .iter()
            .any(|u| u.code == yuri.worker && u.hp != Some(0))
}

/// Policy thresholds that the registry can tune. Algorithm clamps and
/// per-frame steps stay as literals in the planning code below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EconomyPolicy {
    repair_hp_critical: i32,
    repair_hp_normal: i32,
    repair_installments_critical: i32,
    repair_installments_normal: i32,
    repair_installment_floor: i32,
    allocate_window: u32,
    urgent_priority: i32,
    urgent_vehicle_priority: i32,
    power_cash_gate: i32,
    nuclear_cash_gate: i32,
    power_radar_tanks: usize,
    power_radar_siege_tanks: usize,
    power_lab_tanks: usize,
    power_lab_siege_tanks: usize,
    power_siege_cash: i32,
    airfield_radar_cash: i32,
    miner_cash_gate: i32,
    industry_refinery_cash: i32,
    refinery_gain_min: i64,
    refinery_expand_cash: i32,
    refinery_expand_miners: usize,
    refinery_expand_tanks: usize,
    refinery_max_refs: usize,
    radar_cash_gate: i32,
    radar_tanks: usize,
    radar_pressure_tanks: usize,
    lab_cash_gate: i32,
    lab_miners: usize,
    lab_tanks: usize,
    lab_shift_cash: i32,
    lab_shift_tanks: usize,
    lab_super_tanks: usize,
    lab_super_cash: i32,
    expand_cash_gate: i32,
    second_factory_tanks: usize,
    expand_miners: usize,
    expand_tanks: usize,
    tank_utility_scale_bps: i32,
    tank_spawner_utility: i64,
    tank_fallback_utility: i64,
    tank_speed_offset: i32,
    tank_counter_divisor: i64,
    aa_air_tank_divisor: usize,
    aa_tank_threshold: usize,
    aa_tank_divisor: usize,
}

impl EconomyPolicy {
    fn read(k: &crate::options::Overrides) -> Self {
        let v = |p: P| k.get(p);
        let count = |p: P| v(p).max(0) as usize;
        Self {
            repair_hp_critical: v(P::EconomyRepairHpCritical),
            repair_hp_normal: v(P::EconomyRepairHpNormal),
            repair_installments_critical: v(P::EconomyRepairInstallmentsCritical),
            repair_installments_normal: v(P::EconomyRepairInstallmentsNormal),
            repair_installment_floor: v(P::EconomyRepairInstallmentFloor),
            allocate_window: v(P::EconomyAllocateWindow).max(0) as u32,
            urgent_priority: v(P::EconomyUrgentPriority),
            urgent_vehicle_priority: v(P::EconomyUrgentVehiclePriority),
            power_cash_gate: v(P::EconomyPowerCashGate),
            nuclear_cash_gate: v(P::EconomyNuclearCashGate),
            power_radar_tanks: count(P::EconomyPowerRadarTanks),
            power_radar_siege_tanks: count(P::EconomyPowerRadarSiegeTanks),
            power_lab_tanks: count(P::EconomyPowerLabTanks),
            power_lab_siege_tanks: count(P::EconomyPowerLabSiegeTanks),
            power_siege_cash: v(P::EconomyPowerSiegeCash),
            airfield_radar_cash: v(P::EconomyAirfieldRadarCash),
            miner_cash_gate: v(P::EconomyMinerCashGate),
            industry_refinery_cash: v(P::EconomyIndustryRefineryCash),
            refinery_gain_min: i64::from(v(P::EconomyRefineryGainMin)),
            refinery_expand_cash: v(P::EconomyRefineryExpandCash),
            refinery_expand_miners: count(P::EconomyRefineryExpandMiners),
            refinery_expand_tanks: count(P::EconomyRefineryExpandTanks),
            refinery_max_refs: count(P::EconomyRefineryMaxRefs),
            radar_cash_gate: v(P::EconomyRadarCashGate),
            radar_tanks: count(P::EconomyRadarTanks),
            radar_pressure_tanks: count(P::EconomyRadarPressureTanks),
            lab_cash_gate: v(P::EconomyLabCashGate),
            lab_miners: count(P::EconomyLabMiners),
            lab_tanks: count(P::EconomyLabTanks),
            lab_shift_cash: v(P::EconomyLabShiftCash),
            lab_shift_tanks: count(P::EconomyLabShiftTanks),
            lab_super_tanks: count(P::EconomyLabSuperTanks),
            lab_super_cash: v(P::EconomyLabSuperCash),
            expand_cash_gate: v(P::EconomyExpandCashGate),
            second_factory_tanks: count(P::EconomySecondFactoryTanks),
            expand_miners: count(P::EconomyExpandMiners),
            expand_tanks: count(P::EconomyExpandTanks),
            tank_utility_scale_bps: v(P::EconomyTankUtilityScaleBps),
            tank_spawner_utility: i64::from(v(P::EconomyTankSpawnerUtility)),
            tank_fallback_utility: i64::from(v(P::EconomyTankFallbackUtility)),
            tank_speed_offset: v(P::EconomyTankSpeedOffset),
            tank_counter_divisor: i64::from(v(P::EconomyTankCounterDivisor).max(1)),
            aa_air_tank_divisor: count(P::EconomyAaAirTankDivisor).max(1),
            aa_tank_threshold: count(P::EconomyAaTankThreshold),
            aa_tank_divisor: count(P::EconomyAaTankDivisor).max(1),
        }
    }
}

/// Cells of a haulage lane that a building at `at` would cover. A refinery
/// needs the two columns beside its pad, or departing and arriving haulers
/// share a single file and lock each other out.
fn lane_overlap(turn: &Turn, code: &str, at: Cell) -> i32 {
    let yuri = crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri).refinery;
    let size = |code: &str| {
        let (w, h) = turn.book.get(code, "building", 0, None).footprint;
        (w.max(1), h.max(1))
    };
    let depot = |code: &str| turn.book.kind(code) == Kind::Refinery && code != yuri;
    // Both rectangles are given as corner plus size.
    let shared = |a: Cell, (aw, ah): (i32, i32), b: Cell, (bw, bh): (i32, i32)| {
        let w = (a.0 + aw).min(b.0 + bw) - a.0.max(b.0);
        let h = (a.1 + ah).min(b.1 + bh) - a.1.max(b.1);
        w.max(0) * h.max(0)
    };
    let lane = |code: &str, at: Cell| {
        let (w, h) = size(code);
        (Cell(at.0 + w, at.1), (2, h))
    };
    let mut covered = 0;
    for b in &turn.w.bases {
        if depot(b.code) {
            let (corner, extent) = lane(b.code, b.pos);
            covered += shared(corner, extent, at, size(code));
        }
        if depot(code) {
            let (corner, extent) = lane(code, at);
            covered += shared(corner, extent, b.pos, size(b.code));
        }
    }
    covered
}

/// One observation may contain hundreds of sites for a single ready item.
/// Only a site that survived reservation and clearance checks needs a survey.
/// Both production lanes read it, and nothing survives the observation.
#[derive(Default)]
struct Sites {
    layout: std::cell::OnceCell<site::Plan>,
    shore: std::cell::OnceCell<Option<Cell>>,
    inland: std::cell::OnceCell<Option<Cell>>,
}

fn inland_water(turn: &Turn) -> Option<Cell> {
    let w = turn.w;
    let island_mode = turn.policy.maritime()
        && turn.policy.knobs.on("amphibious")
        && (turn.intel.directive.opening == crate::campaign::Opening::Island
            || turn.intel.directive.operation.cut_off());
    if !island_mode || w.count(crate::knowledge::PORT_CODES) > 0 || crate::airsea::has_coast(turn) {
        return None;
    }
    let mut nearest: Option<(i32, Cell)> = None;
    // Keep the original row-major tie break.
    for dy in -28..=28 {
        for dx in -28..=28 {
            let p = Cell(w.home.0 + dx, w.home.1 + dy);
            let d = p.d(w.home);
            if nearest.is_none_or(|b| d < b.0) && crate::airsea::water(turn.map, p) {
                nearest = Some((d, p));
            }
        }
    }
    nearest.map(|(_, p)| p)
}

fn placement(
    turn: &Turn,
    market: &Investment,
    layout: Option<&site::Plan>,
    sites: &Sites,
    assault: Option<&crate::outpost::fortify::Assault>,
    code: &str,
    at: Cell,
) -> i32 {
    let w = turn.w;
    let map = turn.map;
    let s = turn.book.get(code, "building", 0, None);
    let threat = turn
        .intel
        .targets
        .iter()
        .filter(|t| t.enemy && t.danger > 0)
        .map(|t| crate::outpost::fortify::exposure(at, t.center()))
        .sum::<i32>();
    let mut penalty = 0;
    for &o in &w.bases {
        if o.pos.d(at) <= 100 {
            let other = turn.book.profile(o);
            let dist = point(at).distance(point(o.pos));
            let splash = s.blast(&other).at(dist) + other.blast(&s).at(dist);
            if splash > 0 {
                penalty += splash.min(3000) / 2;
            }
            if turn.book.kind(o.code) == Kind::Refinery
                && o.code
                    != crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri).refinery
                && at.d(crate::knowledge::unloading_pad(turn.book, o.code, o.pos)) < 9
            {
                penalty += 420;
            }
        }
    }
    if turn.policy.knobs.on("dock-lane") {
        penalty += lane_overlap(turn, code, at) * 900;
    }
    if let Some(wave) = assault {
        let (rifles, miss) = wave.coverage(at, s.footprint);
        // Keep lane, door, unloading and blast costs intact. Only the
        // weapon's own targets stop repelling it from the firing line.
        return penalty
            + layout.map_or(0, |l| l.traffic(turn, code, at))
            + (threat - rifles) * 5
            + miss;
    }
    if turn.book.kind(code) == Kind::Refinery {
        let gate = crate::knowledge::unloading_pad(turn.book, code, at);
        if code != crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri).refinery
            && (map.obstruction(gate) || map.visible(gate) && !map.walk(gate))
        {
            penalty += 100_000;
        }
        let nearer = |p: Cell| {
            w.bases
                .iter()
                .filter(|o| turn.book.kind(o.code) == Kind::Refinery)
                .map(|o| o.pos.d(p))
                .min()
        };
        // With a layout the walking distance decides instead of a straight line.
        if let Some(cost) = layout.and_then(|l| l.cost(turn, code, at)) {
            return cost
                + penalty
                + threat * 3
                + market.refinery_bias(gate)
                + market
                    .depot_goal
                    .or(market.field_depot())
                    .map_or(0, |p| gate.d(p).min(1600) * 3);
        }
        let score = w
            .ores
            .iter()
            .map(|&(p, g)| {
                let overlap = nearer(p).is_some_and(|d| d <= 64);
                gate.d(p) + if overlap { 100 } else { 0 } - if g { 70 } else { 0 }
            })
            .min()
            .unwrap_or_else(|| {
                map.atlas
                    .deposits
                    .iter()
                    .map(|p| gate.d(*p))
                    .min()
                    .unwrap_or_else(|| at.d(w.home))
            });
        return score
            + penalty
            + threat * 3
            + market.refinery_bias(gate)
            + market
                .depot_goal
                .or(market.field_depot())
                .map_or(0, |p| gate.d(p).min(1600) * 3);
    }
    if s.base_normal
        && !s.naval
        && let Some(wp) = *sites.inland.get_or_init(|| inland_water(turn))
    {
        return penalty + at.d(wp) * 2 + threat * 4;
    }
    if s.base_normal
        && !s.naval
        && let Some(shore) = *sites.shore.get_or_init(|| harbour::shore(turn))
    {
        // The way to the water decides, but nobody is walled in for it.
        penalty += layout.map_or(0, |l| l.traffic(turn, code, at));
        return penalty + at.d(shore) * 2 + threat * 4;
    }
    let front = map.atlas.opposite.unwrap_or(w.rally);
    let stretching = s.base_normal
        && s.adjacent > 0
        && market.stretch.is_some_and(|p| w.home.d(p) <= 1600)
        && (matches!(turn.book.kind(code), Kind::Barracks) || s.power > 0 && !s.explodes);
    if let Some(layout) = layout {
        if stretching && !layout.supplied() {
            // The chain toward the ore decides, but must not close a lane.
            penalty += layout.traffic(turn, code, at);
        } else if let Some(cost) = layout.cost(turn, code, at) {
            return penalty + cost + threat * 5;
        }
    }
    if s.primary.base > 0 || turn.book.facts(code).is_defense {
        let focus = turn
            .intel
            .targets
            .iter()
            .filter(|t| t.enemy && t.danger > 0)
            .min_by_key(|t| w.home.d(t.center()))
            .map_or(w.rally, |t| t.center());
        let dist = at.d(focus).min(2000);
        return penalty + dist + at.d(w.home) / 3;
    }
    if turn.book.kind(code) == Kind::Factory && turn.policy.knobs.on("economy") {
        // Preserve a rear production line when the front is exposed. Distance
        // to the yard and nearby exits limit the extra reinforcement time.
        let approach = turn
            .intel
            .targets
            .iter()
            .filter(|t| t.enemy && t.danger > 0)
            .min_by_key(|t| t.center().d(w.home))
            .map_or(front, |t| t.center());
        let dx = approach.0 - w.home.0;
        let dy = approach.1 - w.home.1;
        let projection =
            ((at.0 - w.home.0) * dx + (at.1 - w.home.1) * dy) * 32 / (dx.abs() + dy.abs()).max(1);
        let door = Cell(at.0 + s.footprint.0 / 2, at.1 + s.footprint.1);
        let exits = (-1..=1)
            .filter(|x| map.walk(Cell(door.0 + x, door.1)))
            .count() as i32;
        let rail = if count_kind(w, turn.book, Kind::Factory) == 0 {
            3
        } else {
            1
        };
        return penalty + at.d(w.home) * 3 + projection * rail + threat * 9 + (3 - exits) * 70;
    }
    if s.base_normal
        && let Some(p) = market.stretch
        && w.home.d(p) <= 1600
        && s.adjacent > 0
    {
        let on_path = at.d(p).min(1000);
        if matches!(turn.book.kind(code), Kind::Factory | Kind::Barracks) {
            return penalty + on_path / 2 + at.d(front).min(3000) / 3 + threat * 4;
        }
        if s.power > 0 && !s.explodes {
            return penalty + on_path + at.d(w.home) / 2 + threat * 8;
        }
    }
    if matches!(turn.book.kind(code), Kind::Factory | Kind::Barracks) {
        return at.d(front) + penalty + threat * 5;
    }
    at.d(w.home) + penalty + threat * 6
}

/// A national bonus must not overturn a measured exchange. When the
/// simulation has no comparable pair, leave the ordinary quota in charge.
fn national_tank(
    country: crate::campaign::Country,
    prices: &crate::exchange::procurement::Table,
    best_line: Option<&str>,
) -> Option<&'static str> {
    let code = country.signature().filter(|c| TANK.contains(c))?;
    let measured = prices.rows.get(code).is_some_and(|r| r.targets > 0);
    (!measured || best_line == Some(code)).then_some(code)
}

fn matchup(unit: crate::rules::Stats, targets: &[&crate::strategic::Target]) -> Option<i64> {
    let mut damage = 0;
    let mut weight = 0;
    for target in targets {
        let importance = i64::from(target.danger.clamp(1, 400));
        damage += crate::valuation::output(unit, &target.stats) * importance;
        weight += importance;
    }
    damage.checked_div(weight)
}

fn choose_tank(
    turn: &Turn,
    offers: &schedule::Offers,
    targets: &[&crate::strategic::Target],
) -> Option<&'static str> {
    let econ = offers.policy;
    let factories = count_kind(turn.w, turn.book, Kind::Factory);
    let mut pool = ["HTNK", "MTNK", "LTNK", "TTNK", "TNKD", "APOC"]
        .into_iter()
        .filter(|code| offers.get(code).is_some())
        .peekable();
    pool.peek()?;
    let reference = turn.book.get("HTNK", "vehicle", 0, None);
    let enemy_entries: Vec<buro_strategy::lanchester::ForceEntry> =
        if turn.policy.knobs.on("lanchester-power") {
            turn.intel
                .targets
                .iter()
                .filter(|t| t.enemy && t.stats.body_known && t.danger > 0)
                .take(16)
                .enumerate()
                .map(|(i, t)| buro_strategy::lanchester::ForceEntry {
                    profile: t.stats.lanchester_profile(i as u16),
                    count_hundredths: 100,
                    arrival_frame: 0,
                    opening_delay: 0,
                    hp_pct: t.object.hp.unwrap_or(100).clamp(1, 100),
                })
                .collect()
        } else {
            Vec::new()
        };
    pool.max_by_key(|&code| {
        let s = turn.book.get(code, "vehicle", 0, None);
        let time = turn.book.duration(s, factories).unwrap_or(600).max(1);
        let price = crate::strategic::price(s).max(1);
        let base = crate::valuation::output(s, &reference).max(0);
        let offense = (matchup(s, targets).unwrap_or(base) + base) / 2;
        // Lanchester square-law utility: sqrt(output * durability).
        let utility = if offense > 0 {
            ((offense as f64 * s.full.max(1) as f64).sqrt()
                * f64::from(econ.tank_utility_scale_bps)
                / 10_000.0)
                .round() as i64
        } else if s.primary.spawner || s.secondary.spawner || s.control_slots > 0 {
            econ.tank_spawner_utility
        } else {
            econ.tank_fallback_utility
        };
        let factor = i64::from((s.speed + econ.tank_speed_offset).clamp(8, 40));
        let base_score = utility * factor * 10_000 / (i64::from(price) * i64::from(time));
        let score = if !enemy_entries.is_empty() {
            let cand = s.lanchester_profile(0);
            let counter = buro_strategy::lanchester::marginal_counter_score(&cand, &enemy_entries);
            base_score + counter / econ.tank_counter_divisor
        } else {
            base_score
        };
        (s.cost_known && s.body_known && s.price > 0, score)
    })
}
#[derive(Clone)]
struct Request {
    priority: u8,
    code: String,
    /// Applies only to this bid, never to another request for the same code.
    scout: crate::fronts::ScoutBid,
}
impl Request {
    fn from_pair((priority, code): (u8, impl Into<String>)) -> Self {
        Self {
            priority,
            code: code.into(),
            scout: crate::fronts::ScoutBid::Ordinary,
        }
    }
    fn scout(
        t: &Turn,
        a: &crate::combat::Activity,
        p: &crate::production::Production,
        danger: bool,
    ) -> Option<Self> {
        let recruit = crate::fronts::request(t, a, p, danger)?;
        if !danger
            && recruit.kind == crate::fronts::ScoutBid::Ordinary
            && schedule::defer_scout(t, a, p, &recruit.bid.1)
        {
            return None;
        }
        Some(Self {
            scout: recruit.kind,
            ..Self::from_pair(recruit.bid)
        })
    }
}

pub fn plan<'a>(
    turn: &Turn<'_, 'a>,
    market: &Investment,
    production: &crate::production::Production,
    grid: crate::blackout::Grid,
    relay: &crate::relay::Requests,
    tasks: &mut crate::combat::Activity,
    out: &mut Plan<'a>,
) -> crate::capacity::Advice {
    let w = turn.w;
    let map = turn.map;
    let book = turn.book;
    let n = |codes: &[&str]| w.count(codes);
    let yard = kind_codes(book, Kind::ConYard);
    let power = kind_codes(book, Kind::Power);
    let refinery = kind_codes(book, Kind::Refinery);
    let factory = kind_codes(book, Kind::Factory);
    let barracks = kind_codes(book, Kind::Barracks);
    let radar = kind_codes(book, Kind::Radar);
    let lab = kind_codes(book, Kind::Lab);
    let miner = role_codes(book, Role::Miner);
    let engineer = role_codes(book, Role::Engineer);
    let superweapon = kind_codes(book, Kind::Superweapon);
    let oil = kind_codes(book, Kind::Oil);
    let cash = w.cash.unwrap_or(0);
    let slack = w.surplus.unwrap_or(0);
    let econ = EconomyPolicy::read(&turn.policy.knobs);
    district::select(turn, market, relay, tasks, out);
    for &b in &w.bases {
        if tasks.retiring.contains(&b.pos) || market.recovering().is_some() {
            continue;
        }
        let dying = b.hp.is_some_and(|hp| hp > 0 && hp <= 22)
            && !(book.kind(b.code) == Kind::ConYard && w.bases.len() == 1)
            && turn.intel.targets.iter().any(|e| {
                e.enemy
                    && e.center().d(b.pos) <= 16 * 16
                    && e.stats.hit(&turn.book.profile(b)).damage > 0
            });
        if dying && let Some(a) = w.actions(b).find(|a| a["kind"] == "sell") {
            out.push((252, Offered(a)));
            continue;
        }
        let critical = crate::emergency::importance(book, b.code) >= 3
            || book.kind(b.code) == Kind::Power && slack < 80;
        // The current host only offers repair when the wrench is off.
        let step = crate::emergency::installment(turn.book, turn.book.profile(b));
        if b.hp.is_some_and(|hp| {
            hp < if critical {
                econ.repair_hp_critical
            } else {
                econ.repair_hp_normal
            }
        }) && cash
            >= if critical {
                step * econ.repair_installments_critical
            } else {
                (step * econ.repair_installments_normal).max(econ.repair_installment_floor)
            }
            && !(book.kind(b.code) == Kind::ConYard
                && (market.selling || market.destination.is_some()))
            && let Some(a) = w.actions(b).find(|a| a["kind"] == "repair")
        {
            out.push((if critical { 248 } else { 178 }, Offered(a)));
        }
    }
    let forecast = production.forecast(turn, 384);
    let battery = crate::outpost::battery::plan(turn, market, tasks, forecast.free.min(cash));
    let sites = Sites::default();
    let mut approaches = std::collections::BTreeMap::new();
    let use_layout = turn.policy.knobs.on("site-plan");
    for cat in ["building", "defense"] {
        if cat == "defense"
            && let Some(a) = battery.place
            && !tasks.reserve.positioned()
            && !tasks.assessment.home_post(turn, text(a, "type"))
        {
            tasks.events.push("outpost_lane_place");
            out.push((250, Offered(a)));
            continue;
        }
        if cat == "defense"
            && tasks.reserve.pending()
            && !market.field_staging()
            && !crate::raiders::besieged(turn)
        {
            continue;
        }
        if let Some(a) = w
            .offers
            .iter()
            .filter(|a| {
                a["kind"] == "place" && a["category"] == cat && tasks.extension.accepts(turn, a)
            })
            .min_by_key(|&&a| {
                let p = Cell::at(a).expect("placement");
                let code = text(a, "type");
                let layout =
                    use_layout.then(|| sites.layout.get_or_init(|| site::Plan::draw(turn, market)));
                let assault = approaches
                    .entry(code)
                    .or_insert_with(|| {
                        use crate::outpost::fortify::Assault;
                        Assault::read(turn, code, tasks.assessment.pickets(turn)).or_else(|| {
                            Assault::landing(turn, code, || tasks.assessment.exposed_beach(turn))
                        })
                    })
                    .as_ref();
                let score = placement(turn, market, layout, &sites, assault, code, p)
                    + district::bias(turn, market, code, p)
                    + market.landing_site(turn, code, p)
                    + tasks.screen.bias(turn, code, p)
                    + crate::outpost::bias(turn, market, code, p)
                    + tasks.extension.bias(code, p)
                    + tasks.zones.bias(turn, code, p)
                    + tasks.colony.bias(code, p)
                    + harbour::shelter(turn, code, p)
                    + if layout.is_some() || assault.is_some() {
                        0
                    } else {
                        crate::outpost::fortify::bias(turn, market, code, p)
                    };
                (tasks.deploying.departures.exposed(turn, code, p), score)
            })
        {
            out.push((250, Offered(a)));
        }
    }
    if let Some(layout) = sites.layout.get() {
        tasks.layout = Some(layout.diagnostic());
    }
    liquidate::plan(turn, market, production, tasks, out);
    lifeline::plan(turn, market, production, tasks, out);
    lifeline::worker(turn, market, production, tasks, out);
    harbour::release(turn, market, tasks, out);
    armor::clear_lane(turn, tasks, out);
    armor::clear_belt(turn, market.active, tasks, out);
    flak::clear_slip(turn, production, tasks, out);
    let plant = grid::plan(turn, market, production, tasks, out);
    let powering = plant.is_some();
    let prices = crate::exchange::procurement::Table::assess(turn, production);
    if turn.policy.record_economy {
        tasks.procurement = prices.diagnostic();
    }
    let mut offers = schedule::Offers::read(w, econ, production);
    offers.screen(tasks.assessment.airspace(turn));
    let targets: Vec<_> = turn
        .intel
        .targets
        .iter()
        .filter(|t| t.enemy && t.danger > 0)
        .take(16)
        .collect();
    let best_line = prices.best_line();
    let column = frugal::column(turn);
    let primary = if column && offers.get("HTNK").is_some() && prices.permit("HTNK") {
        Some("HTNK")
    } else {
        best_line.or_else(|| choose_tank(turn, &offers, &targets))
    };
    // One matchup for both the funded head and the later nomination.
    let crowd_bid = (cash > 0 || market.active == 0 || market.selling)
        .then(|| counter::request(turn, primary))
        .flatten();
    let screen = crowd_bid
        .as_ref()
        .map(|(_, code)| code.as_str())
        .filter(|code| offers.get(code).is_some() && prices.permit(code));
    let focus = focus::plan(turn, market, production, tasks, out, screen);
    for &a in &w.offers {
        if a["kind"] == "resume"
            && focus
                .as_ref()
                .is_none_or(|free| free.contains(&text(a, "category")))
            && market
                .recovering()
                .map_or(cash > 250 || focus.is_some() && cash > 0, |code| {
                    a["type"] == code && cash > 0
                })
        {
            out.push((224, Offered(a)));
        }
    }
    // Keep nomination order stable. All sources pass through the same admission and pricing.
    fn nominate<C: Into<String>>(out: &mut Vec<Request>, rows: impl IntoIterator<Item = (u8, C)>) {
        out.extend(rows.into_iter().map(Request::from_pair));
    }
    let mut requests = Vec::new();
    nominate(&mut requests, plant.map(|code| (246, code)));
    if battery.order.is_some() {
        tasks.events.push("outpost_lane_request");
    }
    nominate(&mut requests, battery.order);
    nominate(&mut requests, tasks.screen.needs.iter().cloned());
    nominate(&mut requests, crate::outpost::requests(turn, market));
    let gathering = tasks.gathering(turn);
    nominate(
        &mut requests,
        crate::outpost::fortify::requests(turn, market, tasks),
    );
    if turn.policy.knobs.on("security") {
        nominate(&mut requests, crate::watch::rear_needs(turn));
    }
    if turn.policy.knobs.on("specials") {
        if turn.policy.knobs.on("emergency") && !market.selling && market.destination.is_none() {
            nominate(&mut requests, crate::emergency::needs(turn));
        }
        nominate(
            &mut requests,
            crate::airsea::needs(turn, tasks.assessment.airspace(turn))
                .into_iter()
                .filter(|(_, code)| prices.permit(code) || turn.policy.maritime()),
        );
        if turn.policy.knobs.on("infiltration") && !tasks.raid_rest {
            nominate(&mut requests, crate::infiltration::needs(turn));
        }
    }
    nominate(&mut requests, specialist::request(turn, production));
    nominate(&mut requests, crate::swarm::requests(turn));
    nominate(&mut requests, crate::raiders::requests(turn));
    nominate(&mut requests, tasks.assessment.requests(turn, market));
    nominate(&mut requests, clinic::request(turn, market, production));
    nominate(&mut requests, insurance::request(turn, production));
    nominate(&mut requests, flak::requests(turn, production));
    nominate(
        &mut requests,
        tasks
            .assessment
            .escort(turn)
            .wanted()
            .filter(|c| !production.requested(c))
            .map(|code| (246, code)),
    );
    nominate(
        &mut requests,
        armor::request(turn, &tasks.assessment, production),
    );
    let mut opening_scout = None;
    if cash > 140
        && turn.policy.knobs.on("fronts")
        && let Some(r) = Request::scout(turn, tasks, production, market.imminent || market.selling)
    {
        if r.scout == crate::fronts::ScoutBid::Ordinary {
            opening_scout = Some(r);
        } else if prices.permit(&r.code) && offers.get(&r.code).is_some() {
            requests.push(r);
        }
    }
    let mut want = |priority, codes: &[&str]| {
        let mut choices = codes
            .iter()
            .copied()
            .filter(|code| prices.permit(code))
            .filter_map(|code| Some((code, text(offers.get(code)?, "category"))));
        let Some(first) = choices.next() else { return };
        // Unknown products and equal scores retain the caller's preference order.
        let candidates = std::iter::once(first).chain(choices.clone());
        let stats = |(code, cat)| book.get(code, cat, 0, None);
        let chosen = if choices.next().is_some() && candidates.clone().any(|c| stats(c).body_known)
        {
            candidates
                .min_by_key(|&c| {
                    let s = stats(c);
                    let value =
                        matchup(s, &targets).unwrap_or_else(|| crate::valuation::intrinsic(s));
                    let price = i64::from(crate::strategic::price(s).max(1));
                    std::cmp::Reverse((value * 1000 / price).clamp(0, 1_000_000))
                })
                .unwrap_or(first)
        } else {
            first
        };
        requests.push(Request::from_pair((priority, chosen.0)));
    };
    let refs = market
        .procurement_sites(turn)
        .max(usize::from(parked_proc(turn)));
    if let Some(code) = market.income_order() {
        want(234, &[code]);
    }
    if let Some(code) = market.second_income_order() {
        want(231, &[code]);
    }
    if let Some(code) = &tasks.zones.need
        && !market.imminent
    {
        // After the workers and before more tanks.
        want(222, &[code.as_str()]);
    }
    if let Some(code) = tasks.colony.request(market) {
        want(243, &[code]);
    }
    if let Some((priority, code)) = tasks.extension.request {
        want(priority, &[code]);
    }
    if let Some((priority, code)) = market.request
        && !(tasks.extension.prefer_chain
            && n(&yard) > 0
            && (book.role(code) == Role::Mcv || crate::knowledge::is_repair_depot(code)))
    {
        want(priority, &[code]);
    }
    for (priority, code) in industry::requests(turn, market, production) {
        want(priority, &[code.as_str()]);
    }
    let built_refs = w.count(&refinery);
    let factories = n(&factory);
    let miners = market.active;
    let tanks = n(TANK);
    let enemy_foot: usize = turn.intel.knowledge.enemies.values().map(|p| p.foot).sum();
    let rush = crate::campaign::rushing(turn);
    let danger = market.imminent;
    if let Some(code) = crate::takeover::buy(turn, relay.staging || tasks.forward.is_some()) {
        want(233, &[code]);
    }
    if relay.engineer {
        want(243, &engineer);
    }
    if tasks.assessment.oil_jobs > n(&engineer)
        && (turn.policy.megawealth() || cash >= if n(&engineer) == 0 { 1000 } else { 2000 })
        && !danger
        && !relay.staging
        && !market.selling
        && !list(w.view, "production")
            .iter()
            .any(|q| book.has_role(text(q, "type"), Role::Engineer))
    {
        want(236, &engineer);
    }
    if relay.escort && !danger && cash >= 650 {
        want(239, SCOUT);
    }
    if let Some(code) = relay.carrier
        && cash >= 500
    {
        want(241, &[code]);
    }
    let raid_at = turn.policy.knobs.get(P::EngineerRaidFrame);
    let raid_count = turn.policy.knobs.get(P::EngineerRaidCount).max(0) as usize;
    if raid_at > 0
        && turn.w.frame >= raid_at as u32
        && n(&engineer) < raid_count
        && tanks >= 2
        && cash >= 500
    {
        want(236, &engineer);
    }
    let directive = &turn.intel.directive;
    if let Some(code) = directive.development.order
        && !danger
        && !market.selling
    {
        want(234, &[code]);
    }
    use crate::campaign::{Country, Opening, Phase};
    use crate::memory::Strategy;
    let air = tasks.assessment.air_threat(turn);
    let yuri_links = crate::knowledge::yard_links_for(crate::knowledge::Faction::Yuri);
    let yuri = n(&[
        yuri_links.yard,
        yuri_links.barracks,
        yuri_links.factory,
        yuri_links.refinery,
    ]) > 0;
    let mut nearby_tech = turn
        .intel
        .targets
        .iter()
        .filter(|t| !t.enemy && TECH.contains(&t.object.code) && t.center().d(w.home) < 1024);
    let useful_tech = nearby_tech.clone().next().is_some();
    let early = map.atlas.sites.iter().any(|(code, p)| {
        (book.kind(code) == Kind::Oil || code == crate::knowledge::AIRPORT_CODE)
            && p.d(w.home) <= 900
    });
    let pressure = turn.policy.style == Style::Pressure;
    let defense_buildings = turn
        .intel
        .targets
        .iter()
        .filter(|t| t.enemy && t.stats.building && t.stats.primary.base > 0)
        .count();
    let heavy_defense = defense_buildings >= 2
        || turn
            .intel
            .targets
            .iter()
            .any(|t| t.enemy && book.facts(t.object.code).is_powered_defense);
    let siege = turn.policy.knobs.on("siege-shift")
        && (directive.operation.siege_pressure() || directive.development.stalled || heavy_defense);
    let reserve = turn.policy.knobs.get(if danger {
        P::EconomyReserveDanger
    } else if pressure {
        P::EconomyReservePressure
    } else {
        P::EconomyReserveCalm
    });

    let mut advice = if turn.policy.knobs.on("economy") && !market.selling {
        crate::capacity::assess(turn, production, primary, reserve)
    } else {
        crate::capacity::Advice::default()
    };
    if turn.policy.knobs.on("lanchester-power") {
        let deficits = directive.operation.prediction.deficits;
        if Assessment::anti_air_gap(turn) && factories > 0 {
            want(222, &["FV", "HTK", "YTNK"]);
        }
        if deficits.siege_gap > 500 && factories > 0 {
            if turn.policy.knobs.get(P::EconomySiegeV3Count).max(0) > 0 {
                want(221, &["SREF", "V3", "APOC", "MGTK"]);
            } else {
                want(221, &["SREF", "APOC", "MGTK"]);
            }
        }
    }
    let mw = turn.policy.megawealth();
    let island_mode = turn.policy.maritime()
        && turn.policy.knobs.on("amphibious")
        && (directive.opening == Opening::Island || directive.operation.cut_off());
    let has_port = w.count(crate::knowledge::PORT_CODES) > 0;
    let industry_dock = |sites, budget| {
        directive.opening == Opening::Industry
            && miners < 3
            && budget >= econ.industry_refinery_cash
            && sites <= 2
    };
    let growth_dock = |sites, budget| {
        budget >= reserve
            && (sites == 1 && factories >= 1
                || sites == 2 && !danger && tanks >= 5 && budget >= 2200
                || yuri && sites < 3
                || sites < econ.refinery_max_refs
                    && market.extension_gain > econ.refinery_gain_min
                    && budget > econ.refinery_expand_cash
                    && tanks >= econ.refinery_expand_tanks
                    && miners < econ.refinery_expand_miners
                    && n(&radar) > 0)
    };
    if !market.selling {
        let power_target: &[&str] = if factories == 0 && (refs > 0 || mw) {
            &factory
        } else if n(&radar) == 0
            && (tanks >= econ.power_radar_tanks || siege && tanks >= econ.power_radar_siege_tanks)
        {
            &radar
        } else if (tanks >= econ.power_lab_tanks || siege && tanks >= econ.power_lab_siege_tanks)
            && n(&lab) == 0
        {
            &lab
        } else if refs == 1 && tanks > 0 && !map.atlas.oil_only {
            &refinery
        } else if n(&[crate::knowledge::siege_code()]) == 0
            && n(&radar) > 0
            && cash > econ.power_siege_cash
        {
            &[crate::knowledge::siege_code()][..]
        } else {
            &[]
        };
        let forecast_need = power_target
            .iter()
            .filter(|&&c| offers.get(c).is_some())
            .map(|c| (-turn.book.get(c, "building", 0, None).power).max(0))
            .next()
            .unwrap_or(0);
        // Do not let a speculative downstream drain preempt the service
        // depot actually requested now. A genuine shortage still wins.
        let need = market
            .funded_unlock()
            .filter(|_| !tasks.extension.prefer_chain)
            .filter(|c| turn.book.known(c))
            .map_or(forecast_need, |c| {
                (-turn.book.get(c, "building", 0, None).power).max(0)
            });
        let installed_slack = grid.expansion_slack(slack);
        if n(&power) == 0
            || installed_slack < 0
            || installed_slack < need && cash >= econ.power_cash_gate
        {
            if n(&power) >= 2
                && cash > econ.nuclear_cash_gate
                && turn.book.get("NANRCT", "building", 0, None).power > 500
            {
                want(247, &["NANRCT"]);
            }
            want(246, &power);
        }
        // Scouts and the first soldiers come half a minute earlier, while
        // the refinery loses only the short barracks build time.
        let prompt = turn.policy.knobs.on("early-barracks") && !mw && w.frame < 3000;
        if n(&barracks) == 0 && (early || useful_tech || prompt || directive.early_entry(w.frame)) {
            want(245, &barracks);
        }
        if refs == 0 && !mw {
            want(if column { 246 } else { 244 }, &refinery);
        }
        if n(&barracks) == 0 {
            want(242, &barracks);
        }
        if muster::restock(turn) {
            want(241, &refinery);
        }
        if factories == 0 && !muster::thrift(turn, market, &tasks.assessment, gathering) {
            want(240, &factory);
        }
        if island_mode && n(&radar) == 0 && cash >= 1000 {
            want(234, &radar);
        }
        if island_mode && has_port && n(&lab) == 0 && cash >= 2200 {
            want(228, &lab);
        }
        // A captured or crate-supplied yard unlocks its own barracks/factory.
        // The house's national restrictions still apply to every offered item.
        if (miners > 0 || n(&oil) > 0)
            && let Some(extra) = advice.extension.as_deref()
        {
            want(
                if book.kind(extra) == Kind::Barracks {
                    224
                } else {
                    223
                },
                &[extra],
            );
        }
        if n(&yard) >= 2 && refs > 0 && cash >= reserve + 2000 && miners >= 1 && tanks >= 3 {
            for (yard, factory, radar, lab) in [
                ("GACNST", "GAWEAP", "GAAIRC", "GATECH"),
                ("NACNST", "NAWEAP", "NARADR", "NATECH"),
                ("YACNST", "YAWEAP", "NAPSIS", "YATECH"),
            ] {
                if n(&[yard]) == 0 || n(&[factory]) == 0 {
                    continue;
                }
                if n(&[radar]) == 0 && !(yard == "GACNST" && n(&["AMRADR"]) > 0) {
                    want(211, &[radar]);
                }
                if n(&[lab]) == 0 {
                    want(210, &[lab]);
                }
            }
        }
        if factories > 0 {
            if directive.opening == Opening::Airfield
                && n(&radar) == 0
                && cash >= econ.airfield_radar_cash
            {
                want(222, &radar);
            }
            if industry_dock(refs, cash) {
                want(221, &refinery);
            }
            let ranged = turn
                .intel
                .targets
                .iter()
                .any(|t| t.enemy && t.stats.primary.range >= 9 * 256);
            let needs_change = w.frame > 7400 || ranged || siege;
            if growth_dock(refs, cash) {
                want(
                    if refs == 1 {
                        228
                    } else if refs == 2 {
                        224
                    } else {
                        217
                    },
                    &refinery,
                );
            }
            if n(&radar) == 0
                && cash >= econ.radar_cash_gate
                && (built_refs >= 2 || cash >= 3400 || air || yuri)
                && ((tanks >= econ.radar_tanks && !pressure)
                    || tanks >= econ.radar_pressure_tanks
                    || air
                    || yuri
                    || needs_change)
            {
                want(218, &radar);
            }
            if (miners > 0 || n(&oil) > 0)
                && let Some(extra) = advice.expand.as_deref()
            {
                want(
                    if book.kind(extra) == Kind::Barracks {
                        201
                    } else if factories == 1 {
                        216
                    } else {
                        201
                    },
                    &[extra],
                );
            }
            if factories == 1
                && !danger
                && built_refs >= 2
                && miners >= econ.expand_miners
                && cash >= econ.expand_cash_gate
                && (tanks >= econ.second_factory_tanks
                    || tanks >= 2 && cash >= if column && miners >= 4 { 1100 } else { 2200 })
            {
                want(237, &factory);
            }
            if !advice.strained
                && miners >= econ.expand_miners
                && tanks >= econ.expand_tanks
                && cash >= econ.expand_cash_gate
                && let Some(product) = primary
            {
                if turn.policy.knobs.on("economy") {
                    let gain = |k| {
                        production.investment(
                            turn,
                            k,
                            product,
                            "vehicle",
                            if danger { 2900 } else { 9750 },
                        )
                    };
                    if n(&["NAINDP"]) == 0
                        && n(&lab) > 0
                        && slack >= 200
                        && gain("NAINDP")
                            > advice
                                .expand
                                .as_deref()
                                .filter(|c| book.kind(c) == Kind::Factory)
                                .map(gain)
                                .unwrap_or(0)
                                .max(0)
                    {
                        want(218, &["NAINDP"]);
                    }
                } else if factories == 1 && miners >= 3 {
                    want(210, &factory);
                }
            }
            if n(&lab) == 0
                && (!advice.strained || needs_change)
                && ((cash >= econ.lab_cash_gate
                    && miners >= econ.lab_miners
                    && tanks >= econ.lab_tanks
                    && !danger)
                    || (needs_change
                        && cash >= econ.lab_shift_cash
                        && tanks >= econ.lab_shift_tanks)
                    || turn.policy.superweapons
                        && tanks >= econ.lab_super_tanks
                        && cash >= econ.lab_super_cash)
            {
                want(
                    if built_refs >= 2 && tanks >= 5 && !danger {
                        226
                    } else {
                        219
                    },
                    &lab,
                );
            }
            if cash > 3500 && slack >= 200 && n(&["NAINDP", "GAOREP"]) == 0 {
                want(188, &["GAOREP"]);
            }
            let cannon_code = crate::knowledge::siege_code();
            let cannon = turn.book.get(cannon_code, "building", 0, None);
            if cannon.cost_known
                && built_refs >= 2
                && tanks >= 4
                && cash >= cannon.price + 1000
                && slack + cannon.power >= 0
                && (n(&[cannon_code]) == 0 || danger && n(&[cannon_code]) < 2)
            {
                want(214, &[cannon_code]);
            }
            if n(&["NATBNK"]) == 0
                && (rush || danger)
                && tanks >= 1
                && cash >= 550
                && turn.book.get("NATBNK", "building", 0, None).bunker
            {
                want(226, &["NATBNK"]);
            }
            if yuri && n(&["YAPSYT"]) == 0 && tanks >= 2 && cash >= 1500 && n(&radar) > 0 {
                if installed_slack < 100 {
                    want(221, &power);
                } else {
                    want(220, &["YAPSYT"]);
                }
            }
            if cash >= 1800
                && (n(&[crate::knowledge::DRONE_CODE]) > 0
                    || turn
                        .intel
                        .targets
                        .iter()
                        .any(|t| t.object.code == crate::knowledge::DRONE_CODE)
                    || w.units
                        .iter()
                        .any(|u| TANK.contains(&u.code) && u.hp.is_some_and(|hp| hp < 45)))
            {
                want(189, &clinic::precaution(turn, production));
            }
            if turn.policy.superweapons
                && cash >= if siege { 2800 } else { 3500 }
                && n(&lab) > 0
                && n(&superweapon) == 0
            {
                if slack >= 200 {
                    want(200, &["NAMISL", "GAWEAT", "YAPPET"]);
                } else {
                    want(200, &power);
                }
            }
            if danger
                && cash >= 1200
                && built_refs >= 2
                && n(&["GAPILL", "NALASR", "YAGGUN", "YAPSYT"]) < 1
            {
                want(214, &["GAPILL", "NALASR", "YAGGUN", "YAPSYT"]);
            }
            let air_frame = turn.policy.knobs.get(P::EconomyAirDefenseFrame).max(0) as u32;
            let air_early = air || air_frame > 0 && w.frame >= air_frame;
            let air_cash = turn.policy.knobs.get(P::EconomyAirDefenseCash).max(0);
            let static_aa_cap = match air {
                true if flak::strict(turn) => flak::wanted(turn),
                true => 3,
                false => 2,
            };
            if air_early && cash >= air_cash && n(&["NASAM", "NAFLAK", "YAGGUN"]) < static_aa_cap {
                // Without current it does not shoot.
                if flak::strict(turn) && slack < 50 {
                    want(215, &power);
                } else {
                    want(215, &["NASAM", "NAFLAK", "YAGGUN"]);
                }
            }
        }
    }
    if cash > 0 || miners == 0 || market.selling {
        if n(&yard) == 0
            && !w
                .bases
                .iter()
                .chain(&w.units)
                .any(|u| book.role(u.code) == Role::Mcv)
            && cash >= 3000
            && !market.selling
            && n(TANK) >= 3
        {
            let mcv = role_codes(book, Role::Mcv);
            want(233, &mcv);
        }
        if !mw
            && (miners == 0
                || miners < market.desired
                    && !pressure
                    && !danger
                    && built_refs >= 2
                    && tanks >= 4
                    && cash >= econ.miner_cash_gate.max(1600)
                    && (miners < 3 || tanks >= 6 && miners < market.desired))
        {
            want(if miners < 3 { 224 } else { 232 }, &miner);
        }
        let aa = flak::MOBILE;
        if tasks.outlook.rich
            && turn.policy.knobs.on("expansion")
            && !danger
            && !pressure
            && !market.selling
            && market.destination.is_none()
            && built_refs >= 2
            && cash >= 2400
            && tanks >= 4
            && miners < tasks.outlook.workers.min(market.desired)
            && miners < 2 * built_refs
            && w.count(&[yuri_links.yard]) == 0
        {
            want(221, &["CMIN", "HARV"]);
        }
        let mobile = if air {
            2 + tanks / econ.aa_air_tank_divisor
        } else {
            0
        }
        .max(if tanks >= econ.aa_tank_threshold {
            1 + tanks / econ.aa_tank_divisor
        } else {
            0
        });
        let hulls = n(aa);
        if hulls < mobile
            || !market.selling
                && (air || !danger)
                && flak::relief(turn, tasks, production, air, mobile)
        {
            want(230, aa);
        }
        let vulnerable = turn.intel.targets.iter().any(|t| {
            t.enemy
                && (TANK.contains(&t.object.code) || book.has_role(t.object.code, Role::Miner))
                && turn
                    .book
                    .get(crate::knowledge::DRONE_CODE, "vehicle", 0, None)
                    .can_parasite(&t.stats)
        });
        if !danger
            && vulnerable
            && tanks >= 2
            && n(&[crate::knowledge::DRONE_CODE]) == 0
            && cash >= 800
        {
            want(229, &[crate::knowledge::DRONE_CODE]);
        }
        if tanks >= 2
            && let Some(code) = national_tank(directive.country, &prices, best_line)
        {
            let owned = n(&[code]);
            if tanks >= 3 && owned < 1 + tanks / 6 && cash > 1300 {
                want(227, &[code]);
            } else if owned == 0
                && directive.phase != Phase::Rebuild
                && cash >= book.get(code, "vehicle", 0, None).price.max(200)
                && (matches!(directive.counter, Strategy::Rush | Strategy::MassArmor)
                    || turn
                        .intel
                        .targets
                        .iter()
                        .any(|t| t.enemy && TANK.contains(&t.object.code)))
            {
                want(225, &[code]);
            }
        }
        if !(island_mode && has_port && w.count(crate::knowledge::SEA_CAPITAL_CODES) < 3)
            && tanks >= 2
            && n(&["SREF", "TELE"]) < if siege { 2 } else { 1 } + tanks / 2
            && cash > 500
        {
            want(if siege { 233 } else { 231 }, &["SREF", "TELE"]);
        }
        // The old fixed quota remains available only to paired ablations.
        // The trigger slot has no direct damage evidence. A stationary
        // target's nominal ceiling cannot justify buying a replacement.
        let v3_cap = if siege {
            turn.policy.knobs.get(P::EconomySiegeV3Count).max(0) as usize
        } else {
            turn.policy.knobs.get(P::EconomyNormalV3Count).max(0) as usize
        };
        if (prices.proven("V3") && (!danger || siege) || !turn.policy.knobs.on("exchange"))
            && tanks >= if siege { 2 } else { 3 }
            && n(&["V3"]) < v3_cap
            && cash > turn.policy.knobs.get(P::EconomyV3CashGate)
        {
            want(if siege { 231 } else { 226 }, &["V3"]);
        }
        let open_top = turn.book.codes_where(|facts| {
            crate::knowledge::group(facts, crate::knowledge::Group::OpenTopCarrier)
        });
        if (turn.policy.knobs.on("carrier-crew") || siege)
            && !danger
            && n(&lab) > 0
            && tanks >= 2
            && !open_top.is_empty()
            && n(&open_top) < 2
            && cash >= 1600
        {
            want(227, &open_top);
        }
        // Keep the reserve and every outstanding bill before adding a lab
        // recruit. Filter before ranking so an unaffordable offer cannot
        // displace an ordinary specialist.
        let available = cash
            .saturating_sub(forecast.committed)
            .saturating_sub(reserve);
        let recruits = crate::knowledge::LEDGER_UNLOCK_CODES
            .iter()
            .copied()
            .filter(|&code| {
                prices.proven(code)
                    && !market.selling
                    && market.destination.is_none()
                    && !directive.phase.holding()
                    && !production.requested(code)
                    && n(&[code]) < 1 + tanks / 6
                    && prices.rows[code].cost <= available
            });
        if tanks >= 2
            && !danger
            && !advice.strained
            && cash > reserve
            && let Some(choice) = prices.best(
                ["MIND", "YURIPR", "YURI", "CAOS", "TELE", "CLEG"]
                    .into_iter()
                    .chain(recruits),
            )
            && n(&[choice]) < 1 + tanks / 6
            && cash >= prices.rows[choice].cost.saturating_add(reserve / 2)
        {
            want(228, &[choice]);
        }
        if tanks >= 2 && n(&["MIND", "DISK"]) < 2 && cash > 1600 {
            want(227, &["MIND", "DISK"]);
        }
        if !danger && cash > 2500 && tanks >= 5 && n(&["DTRUCK"]) == 0 {
            want(224, &["DTRUCK"]);
        }
        let ground_cap_reached = island_mode
            && !danger
            && (tanks + n(&["FV", "HTK", "YTNK"]))
                >= if mw && n(&oil) == 0 {
                    1
                } else if has_port {
                    2
                } else {
                    3
                }
            && cash < 4500;
        if let Some((priority, code)) = &crowd_bid {
            want(*priority, &[code.as_str()]);
        }
        if !ground_cap_reached {
            if let Some(c) = primary {
                if island_mode
                    && has_port
                    && !danger
                    && !column
                    && crowd_bid.is_none()
                    && let Some(guard) = counter::coast_guard(turn, c)
                    && prices.permit(guard)
                    && offers.get(guard).is_some()
                {
                    want(220, &[guard]);
                } else {
                    want(if column && c == "HTNK" { 245 } else { 220 }, &[c]);
                }
            } else {
                want(220, &["YTNK", "FV", "HTK", "MGTK"]);
            }
        }
    }
    let seen_foot = turn
        .intel
        .targets
        .iter()
        .any(|t| t.enemy && t.object.category == "infantry");
    if mw
        && cash > 0
        && !market.selling
        && n(&barracks) > 0
        && n(&["E1", "E2", "INIT", "GGI", "FLAKT"]) < if danger { 3 } else { 1 }
    {
        want(if danger { 248 } else { 221 }, &["E1", "E2", "INIT"]);
    }
    if cash > 140 {
        if let Some(r) = opening_scout {
            want(r.priority, &[r.code.as_str()]);
        }
        if n(SCOUT) == 0
            && (w.frame < 1800
                || turn.policy.crates && turn.policy.knobs.on("crates") && !danger && cash >= 1200)
        {
            want(235, SCOUT);
        }
        if turn.policy.knobs.on("security")
            && let Some(priority) = crate::watch::sentry_priority(turn, grid)
        {
            want(priority, SCOUT);
        }
        if directive.early_entry(w.frame)
            && !relay.staging
            && cash > 750
            && !danger
            && n(&engineer) < if w.frame < 1550 { 2 } else { 1 }
            && n(&yard) == 1
            && turn.policy.knobs.on("specials")
        {
            want(237, &engineer);
        }
        if directive.opening == Opening::Oil
            && !(turn.policy.knobs.on("engineer-survey")
                && turn.policy.knobs.on("oil-race")
                && turn.book.known(crate::knowledge::OIL_DEFAULT))
            && w.frame < 3000
            && cash > 1500
            && n(&engineer) < 2
            && turn
                .map
                .atlas
                .sites
                .iter()
                .filter(|(k, p)| {
                    book.kind(k) == Kind::Oil
                        && w.home.d(*p) < 1024
                        && !w.bases.iter().any(|b| b.pos == *p)
                })
                .count()
                >= 2
        {
            want(234, &engineer);
        }
        if let Some(signature) = directive.country.signature()
            && n(&[signature]) == 0
            && tanks >= 2
        {
            let profile = turn.book.get(signature, "", 0, None);
            let applicable = match directive.country {
                Country::Britain | Country::Iraq => seen_foot,
                Country::France => {
                    n(&radar) > 0
                        && slack >= 100
                        && (danger || directive.opening == Opening::Strongpoint)
                }
                Country::America => n(&radar) == 0,
                Country::Libya | Country::Cuba => {
                    directive.attack() && profile.explodes && cash >= 2000
                }
                Country::Yuri => turn
                    .intel
                    .targets
                    .iter()
                    .any(|t| t.enemy && profile.can_control(&t.stats)),
                // Armor and aircraft are already ranked in their own queues.
                Country::Korea | Country::Germany | Country::Russia | Country::Unknown => false,
            };
            if applicable
                && cash >= profile.price.max(200)
                && !matches!(directive.phase, Phase::Rebuild)
            {
                want(225, &[signature]);
            }
        }
        if !danger
            && n(&engineer) == 0
            && !relay.staging
            && cash > 550
            && (nearby_tech
                .any(|e| crate::tactics::survey::can_hire(turn, e.object.code, e.object.pos))
                || if turn.policy.knobs.on("engineer-survey") {
                    crate::tactics::survey::needs_survey(turn)
                } else {
                    (early && w.frame < 2600) || (tanks > 3 && w.frame % 512 < 64 && cash > 1700)
                })
        {
            want(231, &engineer);
        }
        if cash >= 900
            && tanks >= 1
            && (seen_foot || air)
            && n(&["SNIPE", "DESO", "YURI", "VIRUS"]) < 2
        {
            want(214, &["SNIPE", "DESO", "YURI", "VIRUS"]);
        }
        if !danger && cash >= 1900 && seen_foot && tanks >= 2 && n(&["JUMPJET"]) < 3 {
            want(206, &["JUMPJET"]);
        }
        if !danger
            && cash > 2300
            && n(&["IVAN", "TERROR", "GHOST", "TANY", "BORIS"]) == 0
            && tanks >= 4
        {
            want(205, &["GHOST", "TANY", "BORIS", "IVAN", "TERROR"]);
        }
        if !danger && n(&barracks) > 0 && cash >= 600 && crate::skills::open_seats(turn) > 0 {
            want(224, &["GGI", "FLAKT", "E1", "E2", "INIT"]);
        }
        let enemy_deso = turn
            .intel
            .targets
            .iter()
            .any(|t| t.enemy && t.object.code == "DESO");
        let foot = &["GGI", "E1", "FLAKT", "E2", "INIT"];
        let foot_target = if enemy_deso && !air {
            0
        } else if rush {
            (turn.policy.knobs.get(P::EconomyRushFootBase).max(0) as usize
                + tanks / 2
                + enemy_foot / turn.policy.knobs.get(P::EconomyRushFootEnemyDiv).max(1) as usize)
                .clamp(1, if tanks < 5 { 4 } else { 6 })
        } else if seen_foot || air {
            (2 + tanks / 2).min(if tanks < 5 { 4 } else { 8 })
        } else {
            2
        };
        if n(foot)
            < foot_target
                + if danger && !enemy_deso && tanks >= 4 {
                    2
                } else {
                    0
                }
            && (!advice.strained || danger || n(foot) == 0)
            && (danger && cash >= 420 || cash >= reserve || yuri && n(foot) == 0)
        {
            let basic = if air {
                &["GGI", "FLAKT", "E1", "E2", "INIT"][..]
            } else {
                &["E1", "E2", "INIT"][..]
            };
            want(if danger { 218 } else { 200 }, basic);
        } else if let Some((priority, code)) = muster::request(turn, market, production, gathering)
        {
            want(priority, &[code.as_str()]);
        }
    }
    if frugal::worker(turn, market, production) {
        want(251, &miner);
    }
    if market.field_staging() {
        want(250, &["HTNK", "MTNK", "LTNK"]);
        // The yard waits for its escort. A refinery that starts now stands
        // before it leaves, and the next one belongs to the field ahead.
        let spare = turn.policy.knobs.on("yard-busy")
            && refs == 1
            && !map.atlas.oil_only
            && market.idle_yard(w);
        if spare {
            want(249, &refinery);
        }
        requests.retain(|r| {
            offers.get(&r.code).is_some_and(|a| {
                matches!(text(a, "category"), "vehicle" | "infantry")
                    || spare && refinery.contains(&r.code.as_str())
                    || crate::raiders::urgent(turn, &r.code)
                    || crate::swarm::active(turn)
            })
        });
    } else if let Some((priority, kind)) = district::order(turn, market) {
        want(priority, &kind_codes(book, kind));
    }
    offers.consider(turn, market, tasks, &mut requests);
    // The first refinery unlocks the factory even without a single ore
    // cell. Later docks and workers cannot repay their cost on this ground.
    if map.atlas.oil_only {
        let unlock = refs == 0 && !refinery.iter().any(|code| production.requested(code));
        requests.retain(|r| {
            if book.kind(&r.code) == Kind::Refinery {
                unlock
            } else {
                !book.has_role(&r.code, Role::Miner)
            }
        });
    } else if refs > 0
        && let Some(stock) = market.controlled_ore
    {
        // Opening scripts, production floors and surplus bids share one
        // stock. A separately costed expansion can fund its own first mill.
        let expansion = market.field_depot().is_some()
            || market.depot_goal.is_some()
            || tasks.extension.prefer_chain && market.extension_gain > 0;
        let pending = refinery.iter().any(|code| production.requested(code));
        requests.retain(|r| {
            if book.kind(&r.code) == Kind::Refinery {
                let price = production.quote(turn, &r.code, "building").unwrap_or(2000);
                !pending && (expansion || stock >= (refs as i64 + 1) * i64::from(price.max(1)))
            } else if miners > 0 && book.has_role(&r.code, Role::Miner) && !book.mine_host(&r.code)
            {
                let price = production.quote(turn, &r.code, "vehicle").unwrap_or(1400);
                stock >= (miners as i64 + 1) * i64::from(price.max(1))
            } else {
                true
            }
        });
    }
    let single = market
        .mine_choice(turn, requests.iter().map(|r| (r.priority, r.code.as_str())))
        .map(str::to_owned);
    if let Some(single) = single {
        let mine = |code: &str| code == yuri_links.refinery || code == yuri_links.worker;
        requests.retain(|r| !mine(r.code.as_str()) || r.code == single);
    }
    if let Some(code) = market.recovering() {
        requests.clear();
        requests.push(Request::from_pair((252, code)));
    }
    if let Some((priority, screen)) = crowd_bid {
        counter::break_tie(turn, market, production, &mut requests, priority, &screen);
    }
    advice.schedule = offers.suggest(turn, market, tasks, relay, &mut requests, out);
    if refs >= 2
        && turn.policy.knobs.on("depot-retire")
        && !powering
        && !harbour::active(turn)
        && !liquidate::over(turn, production)
        && !requests
            .iter()
            .any(|r| book.kind(&r.code) == Kind::Refinery)
    {
        // A hypothetical refund may veto a sale. It never funds a start.
        market.retire_depot(turn, production, tasks, out, |code, refund| {
            let budget = cash.saturating_add(refund);
            industry_dock(refs - 1, budget)
                || growth_dock(refs - 1, budget)
                || industry::would_replace(turn, market, production, code)
        });
    }
    advice
}

/// Units that call for planes, like Boris. The planes reload in the air with
/// all their rounds left. The referee takes that for a broken observation and
/// ends the game without a winner, so a won game would be thrown away.
fn calls_planes(book: &Book, code: &str) -> bool {
    book.facts(code).airstrike
}

#[cfg(test)]
mod tests;
