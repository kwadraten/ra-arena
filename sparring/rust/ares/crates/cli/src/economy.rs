use crate::{
    combat::Turn,
    investment::Investment,
    options::Style,
    params::P,
    strategic::{SUPER, point},
};
use crate::{
    execute::{Intent::Offered, Plan},
    world::*,
};

mod district;
mod schedule;

pub const YARD: &[&str] = &["GACNST", "NACNST", "YACNST"];
pub const POWER: &[&str] = &["GAPOWR", "NAPOWR", "YAPOWR", "NANRCT"];
pub const REFINERY: &[&str] = &["GAREFN", "NAREFN", "YAREFN"];
pub const MINER: &[&str] = &["CMIN", "HARV", "SMIN"];
pub const FACTORY: &[&str] = &["GAWEAP", "NAWEAP", "YAWEAP"];
pub const BARRACKS: &[&str] = &["GAPILE", "NAHAND", "YABRCK"];
pub const RADAR: &[&str] = &["GAAIRC", "AMRADR", "NARADR", "NAPSIS"];
pub const LAB: &[&str] = &["GATECH", "NATECH", "YATECH"];
pub const ENGINEER: &[&str] = &["ENGINEER", "SENGINEER", "YENGINEER"];
pub const TANK: &[&str] = &["HTNK", "MTNK", "LTNK", "TTNK", "TNKD", "MGTK", "APOC"];
pub const SCOUT: &[&str] = &["ADOG", "DOG"];
pub const TECH: &[&str] = &[
    "CAOILD", "CAAIRP", "CAPOWR", "CAMACH", "CATHOSP", "CAHOSP", "CAOUTP", "CASLAB",
];

/// Retail GAREFN/NAREFN unloading point, not the center or the factory exit.
pub fn unloading_pad(code: &str, at: Cell) -> Cell {
    if code == "YAREFN" {
        at
    } else {
        Cell(at.0 + 3, at.1 + 1)
    }
}
fn placement(turn: &Turn, market: &Investment, code: &str, at: Cell) -> i32 {
    let w = turn.w;
    let map = turn.map;
    let s = turn.book.get(code, "building", 0, None);
    let threat = turn
        .intel
        .targets
        .iter()
        .filter(|t| t.enemy && t.danger > 0)
        .map(|t| (100 - at.d(t.center())).max(0))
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
            if REFINERY.contains(&o.code)
                && o.code != "YAREFN"
                && at.d(unloading_pad(o.code, o.pos)) < 9
            {
                penalty += 420;
            }
        }
    }
    if REFINERY.contains(&code) {
        let gate = unloading_pad(code, at);
        if code != "YAREFN" && (map.obstruction(gate) || map.visible(gate) && !map.walk(gate)) {
            penalty += 100_000;
        }
        let nearer = |p: Cell| {
            w.bases
                .iter()
                .filter(|o| REFINERY.contains(&o.code))
                .map(|o| o.pos.d(p))
                .min()
        };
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
    let front = map.atlas.opposite.unwrap_or(w.rally);
    if s.primary.base > 0 || matches!(code, "GTGCAN" | "GAPILL" | "NALASR" | "YAGGUN") {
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
    if FACTORY.contains(&code) && turn.policy.knobs.on("economy") {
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
        let rail = if w.count(FACTORY) == 0 { 3 } else { 1 };
        return penalty + at.d(w.home) * 3 + projection * rail + threat * 9 + (3 - exits) * 70;
    }
    if s.base_normal
        && let Some(p) = market.stretch
        && w.home.d(p) <= 1600
        && s.adjacent > 0
    {
        let on_path = at.d(p).min(1000);
        if FACTORY.contains(&code) || BARRACKS.contains(&code) {
            return penalty + on_path / 2 + at.d(front).min(3000) / 3 + threat * 4;
        }
        if s.power > 0 && !s.explodes {
            return penalty + on_path + at.d(w.home) / 2 + threat * 8;
        }
    }
    if FACTORY.contains(&code) || BARRACKS.contains(&code) {
        return at.d(front) + penalty + threat * 5;
    }
    at.d(w.home) + penalty + threat * 6
}

fn choose_tank<'a>(turn: &Turn<'_, 'a>, codes: &[&'static str]) -> Option<&'static str> {
    let rate = |h: ares_search::Hit| {
        let shots = i64::from(h.burst.max(1));
        i64::from(h.damage) * shots * 100 / (i64::from(h.reload.max(1)) + (shots - 1) * 4)
    };
    let w = turn.w;
    let reference = turn.book.get("HTNK", "vehicle", 0, None);
    let enemy_entries: Vec<ares_strategy::lanchester::ForceEntry> =
        if turn.policy.knobs.on("lanchester-power") {
            turn.intel
                .targets
                .iter()
                .filter(|t| t.enemy && t.stats.body_known && t.danger > 0)
                .take(16)
                .enumerate()
                .map(|(i, t)| ares_strategy::lanchester::ForceEntry {
                    profile: t.stats.lanchester_profile(i as u16),
                    count_hundredths: 100,
                    arrival_frame: 0,
                    hp_pct: t.object.hp.unwrap_or(100).clamp(1, 100),
                })
                .collect()
        } else {
            Vec::new()
        };
    let best = codes
        .iter()
        .filter(|&&code| {
            w.offers
                .iter()
                .any(|a| a["kind"] == "produce" && a["type"] == code)
        })
        .max_by_key(|&&code| {
            let s = turn.book.get(code, "vehicle", 0, None);
            let time = turn.book.duration(s, w.count(FACTORY)).unwrap_or(600);
            let hit = s.hit(&reference);
            let mut output = 0i64;
            let mut count = 0;
            for t in turn
                .intel
                .targets
                .iter()
                .filter(|t| t.enemy && !t.stats.building && t.danger > 0)
                .take(12)
            {
                let h = s.hit(&t.stats);
                output += rate(h);
                count += 1;
            }
            let damage = (rate(hit) + output) / (count + 1);
            let factor = (s.speed + 8).clamp(8, 40) as i64;
            let efficiency = damage * (s.full as i64) * factor / (s.price.max(1) as i64);
            let base_score = efficiency * 1000 / i64::from(time.max(1));
            if turn.policy.knobs.on("lanchester-power") && !enemy_entries.is_empty() {
                let cand = s.lanchester_profile(0);
                let counter =
                    ares_strategy::lanchester::marginal_counter_score(&cand, &enemy_entries);
                base_score + counter / 4
            } else {
                base_score
            }
        });
    best.copied()
}
#[derive(Clone, Copy)]
struct Request<'a> {
    priority: u8,
    code: &'a str,
}
fn allocate<'a>(
    turn: &Turn<'_, 'a>,
    production: &crate::production::Production,
    mut requests: Vec<Request>,
    out: &mut Plan<'a>,
) {
    let w = turn.w;
    let mut channels = std::collections::BTreeSet::new();
    let enabled = turn.policy.knobs.on("economy");
    let window = 384;
    let forecast = production.forecast(turn, window);
    let mut cash = if enabled {
        forecast.free
    } else {
        w.cash.unwrap_or(0)
    }
    .clamp(0, 10000000);
    let debt = production.reserve(turn, "", "", window);
    if enabled {
        let repair_reserve = schedule::repair_reserve(turn);
        cash = (cash - repair_reserve).max(0);
    }
    for q in list(w.view, "production") {
        let cat = text(q, "category");
        channels.insert(cat);
    }
    requests.sort_by_key(|r| std::cmp::Reverse(r.priority));
    for r in requests {
        let Some(&a) = w
            .offers
            .iter()
            .find(|a| a["kind"] == "produce" && a["type"] == r.code)
        else {
            continue;
        };
        let cat = text(a, "category");
        if channels.contains(cat) || !production.can_request(cat) {
            continue;
        }
        let installment = if enabled {
            (production.reserve(turn, r.code, cat, window) - debt).max(0)
        } else {
            turn.book.get(r.code, cat, 0, None).price / 2
        };
        let urgent = r.priority >= 235 || cat == "vehicle" && r.priority >= 220;
        if !urgent && cash < installment {
            continue;
        }
        channels.insert(cat);
        cash -= installment;
        out.push((r.priority, Offered(a)));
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
    let n = |codes: &[&str]| w.count(codes);
    let cash = w.cash.unwrap_or(0);
    let slack = w.surplus.unwrap_or(0);
    district::select(turn, market, relay, tasks, out);
    for &b in &w.bases {
        if tasks.retiring.contains(&b.pos) || market.recovering().is_some() {
            continue;
        }
        let critical =
            crate::emergency::importance(b.code) >= 3 || POWER.contains(&b.code) && slack < 80;
        // The current host only offers repair when the wrench is off.
        let step = crate::emergency::installment(turn.book, turn.book.profile(b));
        if b.hp.is_some_and(|hp| hp < if critical { 100 } else { 85 })
            && cash
                >= if critical {
                    step * 2
                } else {
                    (step * 4).max(100)
                }
            && !(YARD.contains(&b.code) && (market.selling || market.destination.is_some()))
            && let Some(a) = w.actions(b).find(|a| a["kind"] == "repair")
        {
            out.push((if critical { 248 } else { 178 }, Offered(a)));
        }
    }
    let battery = crate::outpost::battery::plan(
        turn,
        market,
        tasks,
        production.forecast(turn, 384).free.min(cash),
    );
    for cat in ["building", "defense"] {
        if cat == "defense"
            && let Some(a) = battery.place
            && !tasks.events.contains(&"reserve_intercept")
        {
            tasks.events.push("outpost_lane_place");
            out.push((250, Offered(a)));
            continue;
        }
        if cat == "defense" && tasks.reserve && !market.field_staging() {
            continue;
        }
        if let Some(a) = w
            .offers
            .iter()
            .filter(|a| {
                a["kind"] == "place" && a["category"] == cat && tasks.extension.accepts(turn, a)
            })
            .min_by_key(|a| {
                let p = Cell::at(a).expect("placement");
                let code = text(a, "type");
                placement(turn, market, code, p)
                    + district::bias(turn, market, code, p)
                    + tasks.screen.bias(turn, code, p)
                    + crate::outpost::bias(turn, market, code, p)
                    + tasks.extension.bias(code, p)
            })
        {
            out.push((250, Offered(a)));
        }
    }
    for &a in &w.offers {
        if a["kind"] == "resume"
            && market
                .recovering()
                .map_or(cash > 250, |code| a["type"] == code && cash > 0)
        {
            out.push((224, Offered(a)));
        }
    }
    let prices = crate::exchange::procurement::Table::assess(turn, production);
    if turn.policy.record_economy {
        tasks.procurement = prices.diagnostic();
    }
    let mut requests = vec![];
    if let Some((priority, code)) = battery.order {
        tasks.events.push("outpost_lane_request");
        requests.push(Request { priority, code });
    }
    for &(priority, code) in &tasks.screen.needs {
        requests.push(Request { priority, code });
    }
    for (priority, code) in crate::outpost::requests(turn, market) {
        requests.push(Request { priority, code });
    }
    if turn.policy.knobs.on("security") {
        for (priority, code) in crate::watch::rear_needs(turn) {
            requests.push(Request { priority, code });
        }
    }
    if turn.policy.knobs.on("specials") {
        if turn.policy.knobs.on("emergency") && !market.selling && market.destination.is_none() {
            for (priority, code) in crate::emergency::needs(turn) {
                requests.push(Request { priority, code });
            }
        }
        for (priority, code) in crate::airsea::needs(turn) {
            if prices.permit(code) {
                requests.push(Request { priority, code });
            }
        }
        if turn.policy.knobs.on("infiltration") && !tasks.raid_rest {
            for (priority, code) in crate::infiltration::needs(turn) {
                requests.push(Request { priority, code });
            }
        }
    }
    let mut want = |priority, codes: &[&'static str]| {
        for &code in codes {
            if prices.permit(code)
                && w.offers
                    .iter()
                    .any(|a| a["kind"] == "produce" && a["type"] == code)
            {
                requests.push(Request { priority, code });
                break;
            }
        }
    };
    let refs = market.procurement_sites(turn);
    if let Some(code) = market.income_order() {
        want(234, &[code]);
    }
    if let Some(code) = market.second_income_order() {
        want(231, &[code]);
    }
    if let Some((priority, code)) = tasks.extension.request {
        want(priority, &[code]);
    }
    if let Some((priority, code)) = market.request
        && !(tasks.extension.prefer_chain
            && n(YARD) > 0
            && matches!(
                code,
                "NADEPT" | "GADEPT" | "YAGRND" | "AMCV" | "SMCV" | "PCV"
            ))
    {
        want(priority, &[code]);
    }
    let factories = n(FACTORY);
    let miners = market.active;
    let tanks = n(TANK);
    let danger = market.imminent;
    if let Some(code) = crate::takeover::buy(turn, relay.staging || tasks.forward.is_some()) {
        want(233, &[code]);
    }
    if relay.engineer {
        want(243, ENGINEER);
    }
    if tasks.oil_jobs > n(ENGINEER)
        && cash >= if n(ENGINEER) == 0 { 1000 } else { 2000 }
        && !danger
        && !relay.staging
        && !market.selling
        && !list(w.view, "production")
            .iter()
            .any(|q| ENGINEER.contains(&text(q, "type")))
    {
        want(236, ENGINEER);
    }
    if relay.escort && !danger && cash >= 650 {
        want(239, SCOUT);
    }
    if let Some(code) = relay.carrier
        && cash >= 500
    {
        want(241, &[code]);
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
    let air = directive.counter == Strategy::Air
        || turn.intel.targets.iter().any(|t| {
            t.enemy
                && t.stats.air
                && (t.stats.primary.base > 0 || t.stats.seats > 0)
                && !matches!(t.object.code, "PDPLANE" | "V3ROCKET" | "DMISL" | "CMISL")
        });
    let yuri = n(&["YACNST", "YABRCK", "YAWEAP", "YAREFN"]) > 0;
    let useful_tech = turn
        .intel
        .targets
        .iter()
        .any(|t| !t.enemy && TECH.contains(&t.object.code) && t.center().d(w.home) < 1024);
    let early = map
        .atlas
        .sites
        .iter()
        .any(|(code, p)| matches!(code.as_str(), "CAOILD" | "CAAIRP") && p.d(w.home) <= 900);
    let pressure = turn.policy.style == Style::Pressure;
    let defense_buildings = turn
        .intel
        .targets
        .iter()
        .filter(|t| t.enemy && t.stats.building && t.stats.primary.base > 0)
        .count();
    let heavy_defense =
        defense_buildings >= 2
            || turn.intel.targets.iter().any(|t| {
                t.enemy && matches!(t.object.code, "ATESLA" | "GTGCAN" | "TESLA" | "YAPSYT")
            });
    let siege = turn.policy.knobs.on("siege-shift")
        && (directive.operation.siege_pressure() || directive.development.stalled || heavy_defense);
    let reserve = turn.policy.knobs.get(if danger {
        P::EconomyReserveDanger
    } else if pressure {
        P::EconomyReservePressure
    } else {
        P::EconomyReserveCalm
    });

    let primary = prices
        .best_line()
        .or_else(|| choose_tank(turn, &["HTNK", "MTNK", "LTNK", "TTNK", "TNKD", "APOC"]));
    let mut advice =
        if turn.policy.knobs.on("economy") && !market.selling && market.destination.is_none() {
            crate::capacity::assess(turn, production, primary, reserve)
        } else {
            crate::capacity::Advice::default()
        };
    if turn.policy.knobs.on("lanchester-power") {
        let deficits = directive.operation.prediction.deficits;
        if deficits.anti_air_gap > 400 && factories > 0 {
            want(222, &["FV", "HTK", "YTNK"]);
        }
        if deficits.siege_gap > 500 && factories > 0 {
            want(221, &["SREF", "V3", "APOC", "MGTK"]);
        }
    }
    if turn.policy.knobs.on("macro-director") {
        use ares_strategy::director::StrategicPosture;
        match directive.development.allocation.posture {
            StrategicPosture::Expand if refs < 4 && !danger => want(220, REFINERY),
            StrategicPosture::Develop if n(LAB) == 0 && n(RADAR) > 0 => want(219, LAB),
            _ => {}
        }
    }
    if !market.selling && market.destination.is_none() {
        let power_target = if factories == 0 && refs > 0 {
            FACTORY
        } else if n(RADAR) == 0 && (tanks >= 2 || siege && tanks >= 1) {
            RADAR
        } else if (tanks >= 4 || siege && tanks >= 2) && n(LAB) == 0 {
            LAB
        } else if refs == 1 && tanks > 0 {
            REFINERY
        } else if n(&["GTGCAN"]) == 0 && n(RADAR) > 0 && cash > 2000 {
            &["GTGCAN"][..]
        } else {
            &[]
        };
        let forecast_need = power_target
            .iter()
            .filter(|&&c| {
                w.offers
                    .iter()
                    .any(|a| a["kind"] == "produce" && a["type"] == c)
            })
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
        if n(POWER) == 0 || installed_slack < 0 || installed_slack < need && cash >= 600 {
            if n(POWER) >= 2
                && cash > 2200
                && turn.book.get("NANRCT", "building", 0, None).power > 500
            {
                want(247, &["NANRCT"]);
            }
            want(246, POWER);
        }
        if n(BARRACKS) == 0 && (early || useful_tech || directive.early_entry(w.frame)) {
            want(245, BARRACKS);
        }
        if refs == 0 {
            want(244, REFINERY);
        }
        if n(BARRACKS) == 0 {
            want(242, BARRACKS);
        }
        if factories == 0 {
            want(240, FACTORY);
        }
        // A captured or crate-supplied yard unlocks its own barracks/factory.
        // The house's national restrictions still apply to every offered item.
        if !danger
            && (miners > 0 || n(&["CAOILD"]) > 0)
            && let Some(extra) = advice.extension
        {
            want(if BARRACKS.contains(&extra) { 224 } else { 223 }, &[extra]);
        }
        if n(YARD) >= 2
            && refs > 0
            && !danger
            && !advice.strained
            && cash >= reserve + 2000
            && miners >= 1
            && tanks >= 3
        {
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
            if directive.opening == Opening::Airfield && n(RADAR) == 0 && cash >= 1800 {
                want(222, RADAR);
            }
            if directive.opening == Opening::Industry
                && miners < 3
                && cash >= 1800
                && refs <= 2
                && !danger
            {
                want(221, REFINERY);
            }
            let ranged = turn
                .intel
                .targets
                .iter()
                .any(|t| t.enemy && t.stats.primary.range >= 9 * 256);
            let director_pivot = turn.policy.knobs.on("macro-director")
                && directive.development.allocation.tech_pivot
                    != ares_strategy::director::TechPivot::None;
            let needs_change = if turn.policy.knobs.on("macro-director") {
                director_pivot || ranged || siege
            } else {
                w.frame > 7400 || ranged || siege
            };
            if !danger
                && cash >= reserve
                && (refs == 1
                    || yuri && refs < 3
                    || refs < 4
                        && market.extension_gain > 1200
                        && cash > 3400
                        && miners < 7
                        && n(RADAR) > 0)
            {
                want(217, REFINERY);
            }
            if n(RADAR) == 0
                && cash >= 900
                && ((tanks >= 2 && !pressure) || tanks >= 4 || air || yuri || needs_change)
            {
                want(218, RADAR);
            }
            if !danger
                && (miners > 0 || n(&["CAOILD"]) > 0)
                && let Some(extra) = advice.expand
            {
                want(
                    if BARRACKS.contains(&extra) {
                        201
                    } else if factories == 1 {
                        216
                    } else {
                        201
                    },
                    &[extra],
                );
            }
            if !advice.strained
                && miners >= 2
                && tanks >= 2
                && cash >= 2100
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
                        && n(LAB) > 0
                        && slack >= 200
                        && gain("NAINDP")
                            > advice
                                .expand
                                .filter(|c| FACTORY.contains(c))
                                .map_or(0, gain)
                                .max(0)
                    {
                        want(218, &["NAINDP"]);
                    }
                } else if factories == 1 && miners >= 3 {
                    want(210, FACTORY);
                }
            }
            if n(LAB) == 0
                && (!advice.strained || needs_change)
                && ((cash >= 1800 && miners >= 2 && tanks >= 3 && !danger)
                    || (needs_change && cash >= 1450 && tanks >= 2)
                    || turn.policy.superweapons && tanks >= 2 && cash >= 2500)
            {
                want(219, LAB);
            }
            if cash > 3500 && slack >= 200 && n(&["NAINDP", "GAOREP"]) == 0 {
                want(188, &["GAOREP"]);
            }
            let cannon = turn.book.get("GTGCAN", "building", 0, None);
            if cannon.cost_known
                && cash >= cannon.price + 500
                && slack + cannon.power >= 0
                && (n(&["GTGCAN"]) == 0 || danger && n(&["GTGCAN"]) < 2)
            {
                want(219, &["GTGCAN"]);
            }
            if n(&["NABNKR"]) == 0
                && n(&["E2"]) >= 2
                && cash >= 600
                && tanks >= 1
                && turn.book.get("NABNKR", "building", 0, None).can_occupy
            {
                want(219, &["NABNKR"]);
            }
            if n(&["NATBNK"]) == 0
                && tanks >= 2
                && cash >= 550
                && turn.book.get("NATBNK", "building", 0, None).bunker
            {
                want(219, &["NATBNK"]);
            }
            if yuri && n(&["YAPSYT"]) == 0 && tanks >= 2 && cash >= 1500 && n(RADAR) > 0 {
                if installed_slack < 100 {
                    want(221, POWER);
                } else {
                    want(220, &["YAPSYT"]);
                }
            }
            if cash >= 1800
                && n(&["GADEPT", "NADEPT", "YAGRND"]) == 0
                && (n(&["DRON"]) > 0
                    || turn.intel.targets.iter().any(|t| t.object.code == "DRON")
                    || w.units
                        .iter()
                        .any(|u| TANK.contains(&u.code) && u.hp.is_some_and(|hp| hp < 45)))
            {
                want(189, &["GADEPT", "NADEPT", "YAGRND"]);
            }
            if turn.policy.superweapons
                && cash >= if siege { 2800 } else { 3500 }
                && n(LAB) > 0
                && n(SUPER) == 0
            {
                if slack >= 200 {
                    want(200, &["NAMISL", "GAWEAT", "YAPPET"]);
                } else {
                    want(200, POWER);
                }
            }
            if danger && cash >= 320 && n(&["GAPILL", "NALASR", "YAGGUN", "YAPSYT"]) < 2 {
                want(216, &["GAPILL", "NALASR", "YAGGUN", "YAPSYT"]);
            }
            if air && cash >= 800 && n(&["NASAM", "NAFLAK", "YAGGUN"]) < 2 {
                want(215, &["NASAM", "NAFLAK", "YAGGUN"]);
            }
        }
    }
    if cash > 0 || miners == 0 || market.selling {
        if n(YARD) == 0
            && n(&["AMCV", "SMCV", "PCV"]) == 0
            && cash >= 3000
            && !market.selling
            && !danger
            && n(TANK) >= 3
        {
            want(233, &["AMCV", "SMCV", "PCV"]);
        }
        if miners == 0
            || miners < market.desired
                && !danger
                && !pressure
                && tanks >= 3
                && cash > 1500
                && (refs > 1 && miners < 3 || tanks >= 5 && miners < 6)
        {
            want(232, &["CMIN", "HARV", "SMIN"]);
        }
        let aa = &["FV", "HTK", "YTNK"];
        if tasks.outlook.rich
            && turn.policy.knobs.on("expansion")
            && !danger
            && !market.selling
            && market.destination.is_none()
            && cash >= 2000
            && tanks >= 3
            && miners < tasks.outlook.workers.min(market.desired)
            && miners < 2 * refs
            && w.count(&["YACNST"]) == 0
        {
            want(233, &["CMIN", "HARV"]);
        }
        if air && n(aa) < 1 + tanks / 5 || tanks >= 5 && n(aa) < 1 + tanks / 6 {
            want(230, aa);
        }
        let vulnerable = turn.intel.targets.iter().any(|t| {
            t.enemy
                && (TANK.contains(&t.object.code) || MINER.contains(&t.object.code))
                && turn
                    .book
                    .get("DRON", "vehicle", 0, None)
                    .can_parasite(&t.stats)
        });
        if !danger && vulnerable && tanks >= 2 && n(&["DRON"]) == 0 && cash >= 800 {
            want(229, &["DRON"]);
        }
        if tanks >= 3 && n(&["TTNK", "TNKD"]) < 1 + tanks / 6 && cash > 1300 {
            want(227, &["TTNK", "TNKD"]);
        }
        if tanks >= 2 && n(&["SREF", "TELE"]) < if siege { 2 } else { 1 } + tanks / 2 && cash > 500
        {
            want(if siege { 233 } else { 231 }, &["SREF", "TELE"]);
        }
        // The old fixed quota remains available only to paired ablations.
        // The trigger slot has no direct damage evidence. A stationary
        // target's nominal ceiling cannot justify buying a replacement.
        if (prices.proven("V3") && (!danger || siege) || !turn.policy.knobs.on("exchange"))
            && tanks >= if siege { 2 } else { 3 }
            && n(&["V3"]) < if siege { 3 } else { 2 }
            && cash > 900
        {
            want(if siege { 231 } else { 226 }, &["V3"]);
        }
        if (turn.policy.knobs.on("carrier-crew") || siege)
            && !danger
            && n(LAB) > 0
            && tanks >= 2
            && n(&["BFRT"]) < 2
            && cash >= 1600
        {
            want(227, &["BFRT"]);
        }
        if tanks >= 2
            && !danger
            && !advice.strained
            && cash > reserve
            && let Some(choice) =
                prices.best(&["MIND", "PTROOP", "YURIPR", "YURI", "CAOS", "TELE", "CLEG"])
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
        if let Some(c) = primary {
            want(220, &[c]);
        } else {
            want(220, &["YTNK", "FV", "HTK", "MGTK"]);
        }
    }
    let seen_foot = turn
        .intel
        .targets
        .iter()
        .any(|t| t.enemy && t.object.category == "infantry");
    if cash > 140 {
        if turn.policy.knobs.on("fronts")
            && let Some((priority, code)) = crate::fronts::request(turn)
        {
            want(priority, &[code]);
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
            && n(ENGINEER) < if w.frame < 1550 { 2 } else { 1 }
            && n(YARD) == 1
            && turn.policy.knobs.on("specials")
        {
            want(237, ENGINEER);
        }
        if directive.opening == Opening::Oil
            && !(turn.policy.knobs.on("engineer-survey")
                && turn.policy.knobs.on("oil-race")
                && turn.book.known("CAOILD"))
            && w.frame < 3000
            && cash > 1500
            && n(ENGINEER) < 2
            && turn
                .map
                .atlas
                .sites
                .iter()
                .filter(|(k, p)| {
                    k == "CAOILD" && w.home.d(*p) < 1024 && !w.bases.iter().any(|b| b.pos == *p)
                })
                .count()
                >= 2
        {
            want(234, ENGINEER);
        }
        if let Some(signature) = directive.country.signature()
            && n(&[signature]) == 0
            && tanks >= 2
        {
            let profile = turn.book.get(signature, "", 0, None);
            let applicable = match directive.country {
                Country::Britain | Country::Iraq => seen_foot,
                Country::Germany | Country::Russia => {
                    matches!(directive.counter, Strategy::Rush | Strategy::MassArmor)
                        || turn
                            .intel
                            .targets
                            .iter()
                            .any(|t| t.enemy && TANK.contains(&t.object.code))
                }
                Country::France => {
                    n(RADAR) > 0
                        && slack >= 100
                        && (danger || directive.opening == Opening::Strongpoint)
                }
                Country::America => n(RADAR) == 0,
                Country::Libya | Country::Cuba => {
                    directive.attack() && profile.explodes && cash >= 2000
                }
                Country::Yuri => turn
                    .intel
                    .targets
                    .iter()
                    .any(|t| t.enemy && profile.can_control(&t.stats)),
                Country::Korea | Country::Unknown => false,
            };
            if applicable
                && cash >= profile.price.max(200)
                && !matches!(directive.phase, Phase::Rebuild)
            {
                want(225, &[signature]);
            }
        }
        if !danger
            && n(ENGINEER) == 0
            && !relay.staging
            && cash > 550
            && (useful_tech
                || if turn.policy.knobs.on("engineer-survey") {
                    crate::tactics::survey::needs_survey(turn)
                } else {
                    (early && w.frame < 2600) || (tanks > 3 && w.frame % 512 < 64 && cash > 1700)
                })
        {
            want(231, ENGINEER);
        }
        if cash >= 1900
            && tanks >= 2
            && !(turn.policy.knobs.on("infiltration")
                && turn.policy.knobs.on("spy-raids")
                && turn.policy.knobs.on("specials"))
            && n(&["SPY"]) == 0
            && turn.intel.targets.iter().any(|t| {
                t.enemy && (REFINERY.contains(&t.object.code) || FACTORY.contains(&t.object.code))
            })
        {
            want(211, &["SPY"]);
        }
        if cash >= 900 && tanks >= 1 && n(&["SNIPE", "DESO", "YURI", "VIRUS"]) < 2 {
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
        if !danger && n(BARRACKS) > 0 && cash >= 600 && crate::skills::open_seats(turn) > 0 {
            want(224, &["GGI", "FLAKT", "E1", "E2", "INIT"]);
        }
        let foot = &["GGI", "E1", "FLAKT", "E2", "INIT"];
        if n(foot) < 2 + tanks / 2 + if danger { 3 } else { 0 }
            && (!advice.strained || danger || n(foot) == 0)
            && (danger && cash >= 420 || cash >= reserve || yuri && n(foot) == 0)
        {
            let basic = if air {
                &["GGI", "FLAKT", "E1", "E2", "INIT"][..]
            } else {
                &["E1", "E2", "INIT"][..]
            };
            want(if danger { 218 } else { 200 }, basic);
        }
    }
    if market.field_staging() || market.field_rush() {
        want(250, &["HTNK", "MTNK", "LTNK"]);
        if market.field_rush() {
            want(241, &["E2", "E1", "INIT"]);
        }
        requests.retain(|r| {
            w.offers.iter().any(|a| {
                a["kind"] == "produce"
                    && a["type"] == r.code
                    && matches!(text(a, "category"), "vehicle" | "infantry")
            })
        });
    } else if let Some((priority, codes)) = district::order(turn, market) {
        want(priority, codes);
    }
    if let Some(single) = market.mine_choice(turn, requests.iter().map(|r| (r.priority, r.code))) {
        requests.retain(|r| !matches!(r.code, "YAREFN" | "SMIN") || r.code == single);
    }
    if let Some(code) = market.recovering() {
        requests.clear();
        requests.push(Request {
            priority: 252,
            code,
        });
    }
    if let Some(choice) = schedule::suggest(turn, market, production, tasks, &mut requests, out) {
        advice.schedule = Some(choice);
    } else {
        allocate(turn, production, requests, out);
    }
    advice
}
