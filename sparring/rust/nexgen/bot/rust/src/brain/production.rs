//! UnitConfig and UnitProduction. Selections are made even for occupied queues.
//! Keep the frozen continuations independent of the order sent to the game.
use super::*;
use anyhow::{ensure, Context};
use formula::{Expr, Inputs, Value};
use indexmap::IndexMap;
pub(super) mod fighters;

#[derive(Clone, Default)]
pub(super) struct Policy {
    scores: IndexMap<String, Vec<Score>>,
    pub conditions: HashMap<String, Expr>,
}
#[derive(Clone)]
struct Score {
    unit: String,
    base: Expr,
    bonuses: Vec<(Expr, Expr)>,
    penalty: f64,
    limit: Option<Expr>,
    bands: Option<std::sync::Arc<[Band]>>,
}
// Keep workbook values exact. Time bands are multiplied only when loading
// the table. Refreshing a house just shares the compiled slice.
#[derive(Clone, Debug, Eq, PartialEq)]
enum BandNumber {
    Small(u64),
    Large(Box<str>),
}
type Band = (BandNumber, BandNumber);
impl BandNumber {
    fn scaled(digits: &str, factor: u16) -> Self {
        if let Some(v) = digits.parse::<u64>().ok().and_then(|v| v.checked_mul(u64::from(factor))) {
            return Self::Small(v);
        }
        if factor == 1 {
            return Self::Large(digits.into());
        }
        let mut out = Vec::with_capacity(digits.len() + 5);
        let mut carry = 0u32;
        for d in digits.bytes().rev() {
            carry += u32::from(d - b'0') * u32::from(factor);
            out.push(b'0' + (carry % 10) as u8);
            carry /= 10;
        }
        while carry > 0 {
            out.push(b'0' + (carry % 10) as u8);
            carry /= 10;
        }
        out.reverse();
        Self::Large(String::from_utf8(out).expect("decimal digits").into_boxed_str())
    }
    fn covers(&self, frame: u32) -> bool {
        match self {
            Self::Small(end) => u64::from(frame) <= *end,
            Self::Large(_) => true,
        }
    }
    // Subtract accepted orders before fitting the result to Choice::count.
    // A count above u64::MAX stays above i64::MAX after any i64 debit.
    fn available(&self, accepted: i64) -> i64 {
        match self {
            Self::Small(n) => i64::try_from(i128::from(*n) - i128::from(accepted)).unwrap_or(i64::MAX),
            Self::Large(_) => i64::MAX,
        }
    }
}
// parse_limits accepts decimal digits without signs.
fn band_digits(s: &str) -> Result<String> {
    let mut digits = String::new();
    for c in s.chars() {
        let d = crate::config::decimal_digit(c).context("invalid band digit")?;
        ensure!(digits.len() < 4300, "too many digits in order band");
        digits.push((b'0' + d as u8) as char);
    }
    ensure!(!digits.is_empty(), "missing band digit");
    let normalized = digits.trim_start_matches('0');
    Ok(if normalized.is_empty() { "0" } else { normalized }.into())
}
const LINE_BREAKS: [char; 10] = ['\n','\r','\x0b','\x0c','\x1c','\x1d','\x1e','\u{85}','\u{2028}','\u{2029}'];
fn parse_bands(s: &str) -> Result<Vec<Band>> {
    let mut out = vec![];
    let (mut start, mut previous) = (String::from("0"), String::from("0"));
    // Match str.splitlines(), including CR-only worksheet cells.
    let lines = s.replace("\r\n", "\n");
    for line in lines.split_terminator(LINE_BREAKS) {
        let line: String = line.chars().filter(|&c| !c.is_whitespace() && c != '\x1f').collect();
        let (range, n) = line.split_once("T],").context("invalid cumulative order band")?;
        let (left, end) = range.split_once(',').context("missing upper bound")?;
        let left = if out.is_empty() {
            left.strip_prefix('[')
        } else {
            left.strip_prefix('(').and_then(|s| s.strip_suffix('T'))
        }.context("wrong time interval")?;
        let (lo, hi, n) = (band_digits(left)?, band_digits(end)?, band_digits(n)?);
        ensure!(
            lo == start && (hi.len(), &hi) > (start.len(), &start)
                && (n.len(), &n) >= (previous.len(), &previous),
            "nonconsecutive or decreasing order band"
        );
        out.push((BandNumber::scaled(&hi, 1260), BandNumber::scaled(&n, 1)));
        start = hi;
        previous = n;
    }
    Ok(out)
}
impl Policy {
    pub fn read(units: &Data, counters: &Data) -> Result<Self> {
        let mut policy = Self::default();
        for (name, rows) in units {
            if name == "Passengers" {
                continue;
            }
            let out = policy.scores.entry(name.clone()).or_default();
            for row in rows {
                let reg = cell(row, 1);
                ensure!(
                    !reg.is_empty() && !out.iter().any(|r| r.unit == reg),
                    "missing or duplicate product {name}/{reg}"
                );
                let base = Expr::compile(if cell(row, 2).is_empty() {
                    "0"
                } else {
                    cell(row, 2)
                })?;
                let mut bonuses = Vec::new();
                // Bonus skips blank lines, so splitting CRLF twice is harmless here.
                let space = |c: char| c.is_whitespace() || c == '\x1f';
                for line in cell(row, 3).split(LINE_BREAKS) {
                    let line = line.trim_matches(space);
                    if line.is_empty() {
                        continue;
                    }
                    let (condition, points) =
                        line.rsplit_once(':').context("bonus missing points")?;
                    bonuses.push((
                        Expr::compile(condition.trim_end_matches(space))?,
                        Expr::compile(points.trim_start_matches(space))?,
                    ));
                }
                let penalty = if cell(row, 4).is_empty() {
                    0.
                } else {
                    crate::config::config_float(cell(row, 4))?
                };
                ensure!(
                    penalty.is_finite() && penalty >= 0.,
                    "invalid count penalty"
                );
                let cap = cell(row, 5);
                let (bands, limit) = if reg == "JUMPJET" && cap.starts_with('[') {
                    (Some(parse_bands(cap)?.into()), None)
                } else {
                    (
                        None,
                        (!cap.is_empty()).then(|| Expr::compile(cap)).transpose()?,
                    )
                };
                out.push(Score {
                    unit: reg.into(),
                    base,
                    bonuses,
                    penalty,
                    limit,
                    bands,
                });
            }
        }
        for (name, rows) in counters {
            if matches!(name.as_str(), "Miners" | "Rules") {
                continue;
            }
            let mut groups = HashMap::<(&str, &str), Vec<(f64, f64)>>::new();
            for row in rows {
                let (n, end, _) = counters::band(row)?;
                let group = groups.entry((cell(row, 1), cell(row, 4))).or_default();
                ensure!(
                    group.iter().all(|&(lo, hi)| n > hi || lo > end),
                    "overlapping {name} counters"
                );
                group.push((n, end));
                if !cell(row, 6).is_empty() {
                    policy
                        .conditions
                        .insert(cell(row, 6).into(), Expr::compile(cell(row, 6))?);
                }
            }
        }
        Ok(policy)
    }
    fn rows(&self, registry: &profiles::Countries, nation: &str, all: bool) -> Vec<&Score> {
        let section = self
            .scores
            .get(nation)
            .or_else(|| registry.side(nation).and_then(|side| self.scores.get(side)))
            .or_else(|| self.scores.get("Default"));
        let mut rows: Vec<&Score> = section.into_iter().flatten().collect();
        if all {
            let mut seen: HashSet<_> = rows.iter().map(|r| &r.unit).collect();
            for sheet in self.scores.values() {
                rows.extend(sheet.iter().filter(|r| seen.insert(&r.unit)));
            }
        }
        rows
    }
}

fn flag(b: bool) -> f64 {
    b as u8 as f64
}
fn raw(o: &Object) -> (f64, f64) {
    let a = o.coordinates.unwrap_or_default();
    (f64::from(a.x), f64::from(a.y))
}
fn military(w: &World, o: &Object) -> bool {
    o.object_type != 6
        && !o.is_harvester
        && !w.miner(w.name(o)) && !w.mcv(w.name(o))
        && !matches!(w.name(o),"SLAV"|"SMON")
}
fn killer(id: &str) -> bool {
    matches!(id, "DESO" | "VIRUS" | "SNIPE" | "GHOST" | "TANY")
}
fn western(n: &str) -> bool {
    matches!(
        n,
        "Americans" | "Alliance" | "French" | "Germans" | "British"
    )
}
// UnitFacts reads these rule flags independently of the INI switches in NexGen.
fn unit_fact_flag(value:&str)->bool {
    value.eq_ignore_ascii_case("yes") || value.eq_ignore_ascii_case("true") || value == "1"
}
pub(super) fn air_types(rules: &Ini, t: &Type) -> bool {
    let id = &t.reg_id;
    get(rules, id, "MovementZone").eq_ignore_ascii_case("fly")
        || ["JumpJet", "ConsideredAircraft", "BalloonHover"]
            .iter()
            .any(|key| unit_fact_flag(get(rules, id, key)))
}
pub(super) fn anti_air(rules: &Ini, id: &str) -> bool {
    let armed = |key: &str| {
        let n = get(rules, id, key);
        if n.is_empty() { return false; }
        // UnitFacts.anti_air and the recon planner share these projectile flags.
        unit_fact_flag(get(rules, get(rules, n, "Projectile"), "AA"))
    };
    ["Primary", "Secondary", "ElitePrimary", "EliteSecondary"]
        .into_iter()
        .any(armed)
        || (1..=get(rules, id, "WeaponCount")
            .parse::<usize>()
            .unwrap_or_default())
            .any(|i| armed(&format!("Weapon{i}")) || armed(&format!("EliteWeapon{i}")))
}
pub(super) fn all_tech(v: &View) -> bool {
    // A stale or pre-takeover permission bit cannot grant the player cross-faction access.
    !v.h.current_player && v.snap.masks[3] & (1 << v.h.array_index) != 0
}
pub(super) struct Inventory<'a> {
    owner: u32,
    w: &'a World,
    facts: Facts<'a>,
    foes: Vec<&'a Object>,
    bases: Vec<&'a Object>,
    infantry: HashMap<u32, i32>,
    killers: HashSet<u32>,
    allied: bool,
}
impl<'a> Inventory<'a> {
    pub(super) fn observe(v: &View<'a>, b: &Brain, cash: Option<f64>) -> Self {
        let w = v.w;
        let me = v.h.self_;
        let allied = western(&v.h.faction) || all_tech(v);
        let mut ini = Self {
            owner: me, w,
            allied,
            facts: Default::default(),
            foes: vec![],
            bases: vec![],
            infantry: HashMap::new(),
            killers: HashSet::new(),
        };
        let mut anchors = HashMap::<u32, (bool, Vec<(f64, f64)>)>::new();
        let mut hostile = HashMap::new();
        for h in &v.snap.s.houses {
            if h.defeated
                || matches!(h.name.as_str(), "Neutral" | "Special")
                || matches!(h.faction.as_str(), "Neutral" | "Special")
            {
                continue;
            }
            let foe = situation::economic_enemy(v.h, h);
            if foe {
                ini.facts.countries.push(&h.faction);
            }
            hostile.insert(h.self_, foe);
        }
        let mut aboard: HashMap<u32, Vec<&str>> = HashMap::new();
        let mut active: HashMap<u32, &Object> = HashMap::new();
        let mut possible = vec![];
        let mut trucks = vec![];
        let mut variables = [0i64; 7];
        for o in &v.snap.s.objects {
            let Some(t) = w.types.get(&o.pointer_technotypeclass) else {
                continue;
            };
            let n = t.reg_id.as_str();
            let owner = o.pointer_house;
            if o.transporter != 0 {
                if killer(n) {
                    possible.push(o.transporter);
                }
                if allied && owner == me && o.health > 0 {
                    aboard.entry(o.transporter).or_default().push(n);
                }
            }
            if o.health <= 0 || o.in_limbo {
                continue;
            }
            let Some(&foe) = hostile.get(&owner) else {
                continue;
            };
            if o.object_type == 6 || w.mcv(n) {
                let yard = o.object_type == 6 && w.yard(n);
                let (primary, points) = anchors.entry(owner).or_default();
                if yard && !*primary {
                    points.clear();
                    *primary = true;
                }
                if yard || !*primary {
                    points.push(raw(o));
                }
            }
            let military = military(w, o);
            let air =
                o.object_type != 6 && (o.object_type == 2 || w.flyers.contains(&t.pointer_self));
            let value = i64::from(t.cost);
            if military {
                variables[foe as usize] += value;
            }
            if foe {
                ini.foes.push(o);
                *ini.facts.enemy.entry(n).or_default() += 1;
                if o.object_type != 6 && matches!(n, "FV" | "BFRT") {
                    active.insert(o.pointer_self, o);
                }
                if killer(n) {
                    ini.killers.insert(owner);
                }
                if air {
                    variables[2] += value;
                }
                if o.object_type == 15 {
                    *ini.infantry.entry(owner).or_default() += t.cost;
                    if n != "DESO" {
                        variables[3] += value;
                    }
                }
                if matches!(n, "DISK" | "JUMPJET" | "SCHP") {
                    variables[4] += value;
                    variables[5] += value;
                }
                if n == "ZEP" {
                    variables[5] += value;
                }
            } else if owner == me {
                if o.object_type == 6 {
                    ini.bases.push(o);
                }
                if b.special_owns(o)
                {
                    continue;
                }
                *ini.facts.own.entry(n).or_default() += 1;
                if o.object_type == 1 && military && !air && matches!(queue(t), 2 | 3) {
                    variables[6] += value;
                }
                if allied {
                    trucks.push(o);
                }
            }
        }
        for (station,mobile) in &w.ident.mobile {
            if mobile==w.ident.choice(&v.h.faction,6){
                let count=ini.facts.count(station);
                *ini.facts.own.entry(mobile).or_default()+=count;
            }
        }
        for ptr in possible {
            if let Some(host) = active.get(&ptr) {
                ini.killers.insert(host.pointer_house);
            }
        }
        if !aboard.is_empty() {
            for o in trucks {
                let Some(crew) = aboard.get(&o.pointer_self) else {
                    continue;
                };
                let chassis = w.name(o);
                for row in v.books.cfg.unit.get("Passengers").into_iter().flatten() {
                    let id = cell(row, 0);
                    let Some(recipe) = v.books.cfg.passengers.get(id) else {
                        continue;
                    };
                    if chassis == recipe.vehicle
                        && crew.len() == recipe.crew.len()
                        && crew.iter().all(|&n| {
                            crew.iter().filter(|&&c| c == n).count()
                                == recipe.crew.iter().filter(|c| *c == n).count()
                        })
                    {
                        *ini.facts.own.entry(id).or_default() += 1;
                        *ini.facts.own.entry(chassis).or_default() -= 1;
                        break;
                    }
                }
            }
        }
        let vars = &mut ini.facts.vars;
        for (i, name) in [
            "OwnAndAlliedArmyValue",
            "EnemyArmyValue",
            "EnemyAirValue",
            "EnemyNonDesoInfantryValue",
            "EnemyMobileAirValue",
            "EnemyMobileAirKirovValue",
            "OwnTankValue",
        ]
        .into_iter()
        .enumerate()
        {
            if i < 4 || allied {
                vars.insert(name, variables[i] as f64);
            }
        }
        for key in [
            "EatenFieldsValue",
            "InitialEnemyLandDistance",
            "OwnAndAlliedLandArmyValue",
            "EnemyLandArmyValue",
            "GameTimeT",
            "SurvivalPressure",
            "TeamBattleGrade",
            "EnemyBuildingLandDistance",
        ] {
            if let Some(&n) = v.facts.vars.get(key) {
                vars.insert(key, n);
            }
        }
        if !w.ground.terrain.is_empty() {
            for key in [
                "NoEnemyLandConnection",
                "ConnectedSeaHasAlliedEnemy",
                "HighestConnectedSeaScore",
            ] {
                if key == "HighestConnectedSeaScore" && v.facts.var("HasConnectedSea") == 0. {
                    continue;
                }
                if let Some(&n) = v.facts.vars.get(key) {
                    vars.insert(key, n);
                }
            }
        }
        vars.insert("EnemyHasInfantryKillers", flag(!ini.killers.is_empty()));
        if let Some(n) = cash {
            vars.insert("CashAfterT", n);
        }
        for (&owner, _) in &hostile {
            let base = match v.snap.duel {
                Some(duel) if duel.enemy == owner => duel.base,
                _ => b.mining.anchor(owner),
            };
            if let Some((x, y)) = base {
                anchors
                    .entry(owner)
                    .or_insert_with(|| (false, vec![(f64::from(x) * 256., f64::from(y) * 256.)]));
            }
        }
        if let Some((_, own)) = anchors.get(&me) {
            let mut best = None;
            for h in &v.snap.s.houses {
                if hostile.get(&h.self_) != Some(&true) {
                    continue;
                }
                let Some((_, target)) = anchors.get(&h.self_) else {
                    continue;
                };
                let mut d = f64::INFINITY;
                for &(x, y) in own {
                    for &(i, j) in target {
                        d = d.min((x - i).hypot(y - j));
                    }
                }
                let choice = (d, h.array_index, h.self_);
                if best.is_none_or(|t| choice < t) {
                    best = Some(choice);
                }
            }
            if let Some((_, _, owner)) = best {
                let aa = ini
                    .foes
                    .iter()
                    .filter(|o| {
                        o.pointer_house == owner && w.aa_types.contains(&o.pointer_technotypeclass)
                    })
                    .map(|o| i64::from(w.types[&o.pointer_technotypeclass].cost))
                    .sum::<i64>();
                vars.insert("NearestEnemyAntiAirValue", aa as f64);
            }
        }
        ini
    }
    fn near(&self, b: &Object, u: &Object, r: f64) -> bool {
        let from = point(b);
        let to = point(u);
        (dist(from, to) as f64).sqrt() <= r + 6.
            && self.w.ground.survey.distance(&self.w.nav, from, to, false) <= r
    }
}
impl Inventory<'_> {
    fn refresh_miners(&mut self, nation: &str, obs: &mut mining::Observations) -> Option<f64> {
        self.facts.vars.remove("SurvivalPressure");
        let pressure = self.w.books(self.owner).listener.mining.evaluate_with(nation, &self.facts, Some(self), obs);
        if let Some(n) = pressure {
            self.facts.vars.insert("SurvivalPressure", n);
        }
        pressure
    }
}
impl Inputs for Inventory<'_> {
    fn read(&self, name: &str) -> Option<Value> {
        self.variable(name).map(|n| Value::fact(name, n))
    }
    fn variable(&self, n: &str) -> Option<f64> {
        self.facts.vars.get(n).copied()
    }
    fn invoke(&self, func: &str, args: &[Value]) -> Option<f64> {
        let f = &self.facts;
        let count = |id: &str| self.w.by(id).map(|_| f.hostile(id));
        let players = |n: &str| {
            f.countries
                .iter()
                .filter(|c| n.split(',').any(|k| k == **c))
                .count() as f64
        };
        let total = f.countries.len().max(1) as f64;
        Some(match (func, args) {
            ("EnemyCount", [n]) => count(n.text()?)? as f64,
            ("OwnCount", [n]) => {
                let id = n.text()?;
                self.w.by(id)?;
                f.count(id) as f64
            }
            ("EnemyHasAny", [n]) => {
                let mut any = false;
                for id in n.text()?.split(',') {
                    if count(id.trim())? > 0 {
                        any = true;
                        break;
                    }
                }
                flag(any)
            }
            ("EnemyPlayers", [n]) => players(n.text()?),
            ("EnemyPlayerRatio", [n]) => players(n.text()?) / total,
            ("EnemySideRatio", [n]) => {
                let name = n.text()?;
                f.countries
                    .iter()
                    .filter(|c| self.w.catalog.countries.side(c) == Some(name))
                    .count() as f64
                    / total
            }
            ("EnemyBuildingsWithinLand", [r]) => {
                let r = r.numeric()?;
                flag(self.bases.iter().any(|b| {
                    self.foes
                        .iter()
                        .any(|o| o.object_type == 6 && self.near(b, o, r))
                }))
            }
            ("EnemyNearBuildings", [id, r]) if self.allied => {
                let (id, r) = (id.text()?, r.numeric()?);
                self.foes
                    .iter()
                    .filter(|o| {
                        self.w.name(o) == id && self.bases.iter().any(|b| self.near(b, o, r))
                    })
                    .count() as f64
            }
            ("NearbyVulnerableInfantryHouse", [r, value]) => {
                let (r, value) = (r.numeric()?, value.numeric()?);
                flag(self.foes.iter().any(|o| {
                    o.object_type == 6
                        && !self.killers.contains(&o.pointer_house)
                        && self
                            .infantry
                            .get(&o.pointer_house)
                            .is_some_and(|&n| n as f64 >= value)
                        && self.bases.iter().any(|b| self.near(b, o, r))
                }))
            }
            ("EnemyArmyNearMain", [r, value]) => {
                let (r, value) = (r.numeric()? * 256., value.numeric()?);
                flag(
                    self.bases
                        .iter()
                        .filter(|b| {
                            self.w
                                .specs
                                .get(&b.pointer_technotypeclass)
                                .is_some_and(|s| s.base)
                        })
                        .any(|b| {
                            let (x, y) = raw(b);
                            self.foes
                                .iter()
                                .filter(|o| {
                                    let (i, j) = raw(o);
                                    military(self.w, o) && (x - i).hypot(y - j) <= r
                                })
                                .map(|o| self.w.types[&o.pointer_technotypeclass].cost as f64)
                                .sum::<f64>()
                                >= value
                        }),
                )
            }
            _ => return None,
        })
    }
}

#[derive(Default)]
struct Evaluation {
    owner: u32,
    own: HashMap<String, i32>,
    targets: IndexMap<String, i32>,
    limits: HashMap<String, Option<i64>>,
    scores: IndexMap<String, f64>,
    bands: Option<std::sync::Arc<[Band]>>,
}
fn fighter(n: &str) -> bool {
    matches!(n, "BEAG" | "ORCA")
}
impl Score {
    fn score(&self, ctx: &impl Inputs, surplus: i32) -> Option<f64> {
        let mut value = self.base.evaluate(ctx)? - self.penalty * f64::from(surplus);
        for (condition, points) in &self.bonuses {
            if condition.evaluate(ctx)? != 0. {
                value += points.evaluate(ctx)?;
            }
        }
        Some(value)
    }
}
impl Evaluation {
    // The workbook limits *combat* dogs to a multiple of the tank count.
    // One scout is useful before the first tank. Only raise that specific
    // zero cap. A missing observation, native limit or other cap still wins.
    fn promote_scout(&mut self, reg: &str, pending: &Counts) {
        if n(pending, reg) != 0 || n(&self.own, reg) != 0 {
            return;
        }
        if matches!(reg, "DOG" | "ADOG") && self.limits.get(reg) == Some(&Some(0)) {
            self.limits.insert(reg.into(), Some(1));
        }
        let priority = self.scores.values().copied().fold(0., f64::max) + 1.;
        self.scores.insert(reg.into(), priority);
    }

    fn refresh(input: &Inventory, nation: &str, all: bool) -> Self {
        let w = input.w;
        let x = &input.facts;
        let books = w.books(input.owner);
        let rules = &books.listener.production;
        let rows = counters::policies(&books.cfg.counter, &w.catalog.countries, nation, all);
        let targets = counters::calculate(x, &rows, |s| {
            rules
                .conditions
                .get(s)
                .and_then(|e| e.evaluate(input))
                .is_some_and(|x| x != 0.)
        });
        let mut ev = Self {
            owner: input.owner,
            own: x.own.iter().map(|(&k, &n)| (k.into(), n)).collect(),
            targets,
            ..Default::default()
        };
        for rule in rules.rows(&w.catalog.countries, nation, all) {
            let n = &rule.unit;
            if n == "JUMPJET" {
                ev.bands = rule.bands.clone();
            }
            let mut limit = None;
            if let Some(expr) = &rule.limit {
                limit = expr.evaluate(input).map(|n| n.floor().max(0.) as i64);
                ev.limits.insert(n.clone(), limit);
                if limit.is_none() {
                    continue;
                }
            }
            if fighter(n) {
                let docks = ["GAAIRC", "AMRADR"]
                    .iter()
                    .map(|id| {
                        x.count(id)
                            * get(&w.cfg.rules, id, "NumberOfDocks")
                                .parse::<i32>()
                                .unwrap_or_default()
                    })
                    .sum::<i32>();
                if docks == 0 {
                    continue;
                }
                let Some(score) = rule.score(input, 0) else {
                    continue;
                };
                let demand = score.floor().max(0.);
                let other = x.count(if n == "BEAG" { "ORCA" } else { "BEAG" });
                let room = i64::from((docks - other).max(0));
                let cap = room.min(demand as i64).min(limit.unwrap_or(room));
                ev.limits.insert(n.clone(), Some(cap));
                ev.scores.insert(n.clone(), demand);
            } else {
                let effective =
                    (x.count(n) - ev.targets.get(n).copied().unwrap_or_default()).max(0);
                if let Some(score) = rule.score(input, effective) {
                    ev.scores.insert(n.clone(), score);
                }
            }
        }
        ev
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Intent {
    Stop,
    Miners,
    Replace(bool),
    Normal,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Choice {
    pub reg: String,
    pub value: f64,
    pub count: Option<i64>,
}
impl Choice {
    pub(super) fn one(reg: &str, value: f64) -> Self {
        Self {
            reg: reg.into(),
            value,
            count: Some(1),
        }
    }
}
#[derive(Default, Debug)]
pub(super) struct Selection {
    pub orders: [Option<Choice>; 6],
    pub budget: [Vec<Choice>; 6],
    pub loadout: Option<String>,
    pub counter_loadout: Option<String>,
    pub counter_queue:[bool;6],
    #[cfg(test)]
    regular_surplus: HashMap<String,i32>,
    pub task_owner:[Option<(usize,u32)>;6],
    pub miner_queue:[bool;6],
    pub own_recipes:HashMap<String,i32>,
    pub pending_recipes:HashMap<String,i32>,
    current: Option<(u32, Intent, Option<f64>, Option<i64>)>,
}
type Counts = HashMap<String, i32>;
fn n(map: &Counts, k: &str) -> i32 {
    map.get(k).copied().unwrap_or_default()
}
#[derive(Default)]
struct Queued {
    all: Counts,
    regular: Counts,
}
impl Queued {
    fn current(v: &View, b: &Brain) -> Self {
        let mut reserved = [false; 6];
        let mut busy = reserved;
        for t in b
            .tasks
            .tasks
            .values()
            .filter(|t| t.stage == task_book::Stage::Active)
        {
            for r in &t.requests {
                if matches!(
                    r.state,
                    task_book::State::Ordered | task_book::State::Producing
                ) {
                    if let Some(t) = v.w.by(&r.reg) {
                        reserved[queue(t)] = true;
                    }
                }
            }
        }
        let mut out = Self::default();
        let mut consider = |t: &Type, native: bool| {
            if v.w.ident.mobile.contains_key(&t.reg_id) {
                out.all.insert(t.reg_id.clone(), 1);
                out.regular.insert(t.reg_id.clone(), 1);
            }
            let q = queue(t);
            if q < 2 || (!native && busy[q]) {
                return;
            }
            if native {
                busy[q] = true;
            }
            // A known production class can occupy its physical queue even
            // while its name cannot be resolved in the current catalog.
            if t.reg_id.is_empty() {
                return;
            }
            *out.all.entry(t.reg_id.clone()).or_default() += 1;
            if !reserved[q] {
                *out.regular.entry(t.reg_id.clone()).or_default() += 1;
            }
        };
        for (_, _, t) in &v.factories {
            consider(t, true);
        }
        for t in v.pending() {
            consider(t, false);
        }
        out
    }
}
#[derive(Default)]
pub(super) struct Admissions {
    session: Option<(u64, u32)>,
    frame: u32,
    accepted: i64,
    active: bool,
    // One in-flight order per infantry queue. Match the rule at submission
    // even if refresh, expiry or a config switch precedes its receipt.
    pending_cap: Option<bool>,
}
impl Admissions {
    fn remaining(
        &mut self,
        session: (u64, u32),
        frame: u32,
        queued: i32,
        bands: &[Band],
    ) -> Option<i64> {
        if self.session != Some(session) || frame < self.frame {
            self.session = Some(session);
            self.accepted = i64::from(queued);
            if self.pending_cap.is_some() {
                self.pending_cap = Some(false);
            }
        }
        self.frame = frame;
        let left = bands
            .iter()
            .find(|(end, _)| end.covers(frame))
            .map(|(_, limit)| limit.available(self.accepted));
        self.active = left.is_some();
        left
    }
    pub fn admitted(&mut self) {
        if self.pending_cap.take().unwrap_or(self.active) {
            self.accepted += 1;
        }
    }
}
fn stage_permits(id: &str, remaining: Option<i64>) -> bool {
    id != "JUMPJET" || remaining.is_none_or(|n| n > 0)
}
impl Selection {
    // The special task pass runs after regular scoring, in the same turn.
    pub(super) fn permits(&self, id: &str) -> bool {
        stage_permits(id, self.current.and_then(|(_, _, _, n)| n))
    }
    fn cap(&mut self, mut left: i64) {
        self.budget[2].retain_mut(|c| {
            if c.reg != "JUMPJET" {
                return true;
            }
            if left <= 0 {
                return false;
            }
            let take = left.min(c.count.unwrap_or(left));
            c.count = Some(take);
            left -= take;
            true
        });
    }
}
// CanBuild is a predicate per type. Keep the ordered seats for assembly and
// for the counter rule's stricter requirement when a type is unavailable.
fn crew_types(crew: &[String]) -> impl Iterator<Item = &String> {
    crew.iter().enumerate().filter_map(|(i, unit)| {
        (!crew[..i].contains(unit)).then_some(unit)
    })
}
impl Evaluation {
    fn choose(
        &self,
        w: &World,
        nation: &str,
        all: bool,
        miners: &mining::Observations,
        pending: &Counts,
        intent: Intent,
        remaining: Option<i64>,
        can: impl Fn(&Type) -> bool,
    ) -> Selection {
        let mut selected = Selection::default();
        if intent == Intent::Stop {
            return selected;
        }
        let mut own = self.own.clone();
        for (k, &num) in pending {
            *own.entry(k.clone()).or_default() += num;
        }
        for (station,mobile) in &w.ident.mobile {
            if n(pending,station)>0{*own.entry(mobile.clone()).or_default() += n(pending,station);}
        }
        // Missing key means no cap. A configured cap without an observation blocks the row.
        let limits = |id: &str| {
            [
                miners.limits.get(id).copied(),
                self.limits.get(id).copied(),
            ].into_iter().flatten()
        };
        let eligible = |id: &str, force: bool| -> Option<usize> {
            if !force && limits(id).any(|cap| cap.is_none_or(|k| i64::from(n(&own, id)) >= k))
            {
                return None;
            }
            if !stage_permits(id, remaining) {
                return None;
            }
            let t = w.producible(id)?;
            (matches!(t.r#type, 16 | 40 | 3) && can(t)).then(|| queue(t))
        };
        if intent != Intent::Normal {
            let miner = intent == Intent::Miners;
            let id = w.ident.choice(nation,if miner{6}else{7});
            let queued = n(pending,id)>0 || w.ident.deployed(id).is_some_and(|station|n(pending,station)>0);
            if !queued && intent != Intent::Replace(false) {
                if let Some(q) = eligible(id, true) {
                    let choice = Choice::one(id, 1.);
                    selected.budget[q].push(choice.clone());
                    selected.orders[q] = Some(choice);
                }
            }
            return selected;
        }
        let books = w.books(self.owner);
        if books.listener.unit_rev == 0 {
            return selected;
        }
        let recipes = &books.cfg.passengers;
        let mut quotas = vec![];
        let mut loads = vec![];
        for (id, &target) in &self.targets {
            let short = target - n(&own, id);
            if short <= 0 {
                continue;
            }
            let ratio = f64::from(short) / f64::from(target);
            let key = (-ratio, -short, id.as_str());
            if let Some(recipe) = recipes.get(id) {
                if eligible(&recipe.vehicle, false).is_some()
                    && crew_types(&recipe.crew).all(|r| {
                        eligible(r, false).is_some()
                            || n(&own, r) >= recipe.crew.iter().filter(|&s| s == r).count() as i32
                    })
                {
                    loads.push(key);
                }
            } else if let Some(q) = eligible(id, false) {
                quotas.push((key, target, q));
            }
        }
        quotas.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        for &((ratio, _, reg), _, q) in &quotas {
            selected.counter_queue[q]=true;
            selected.orders[q].get_or_insert_with(|| Choice::one(reg, -ratio));
        }
        let mut deficits = vec![];
        if let Some(target) = miners.target {
            for id in books.listener.mining.miners(nation) {
                if let Some(q) = eligible(id, false) {
                    if i64::from(n(&own, id)) < target {
                        if selected.orders[q].is_none(){selected.miner_queue[q]=true;}
                        deficits.push((id, target, q));
                        selected.orders[q].get_or_insert_with(|| Choice::one(id, 1.));
                    }
                }
            }
        }
        let mut composites = vec![];
        let mut candidates: [Vec<(f64, &str, f64)>; 6] = Default::default();
        for (id, &score) in &self.scores {
            if score <= 0. {
                continue;
            }
            let surplus = (n(&own, id) - self.targets.get(id).copied().unwrap_or_default()).max(0);
            #[cfg(test)]
            selected.regular_surplus.insert(id.clone(),surplus);
            let rank = (f64::from(surplus) + 1.) / score;
            if let Some(recipe) = recipes.get(id) {
                if w.by(id).is_none()
                    && eligible(&recipe.vehicle, false).is_some()
                    && self
                        .limits
                        .get(id)
                        .is_none_or(|cap| i64::from(n(&own, id)) < cap.unwrap_or_default())
                    && crew_types(&recipe.crew)
                        .all(|r| eligible(r, false).is_some() || n(&own, r) > 0)
                {
                    composites.push((rank, id.as_str()));
                }
            } else if let Some(q) = eligible(id, false) {
                candidates[q].push((if q == 2 { -score } else { rank }, id, score));
            }
        }
        for (q, rows) in candidates.iter_mut().enumerate() {
            rows.sort_by(|a, b| a.partial_cmp(b).unwrap());
            if let Some(&(_, id, value)) = rows.first() {
                selected.orders[q].get_or_insert_with(|| Choice::one(id, value));
            }
        }
        if let Some(&(_, _, id)) = loads.iter().min_by(|a, b| a.partial_cmp(b).unwrap()) {
            selected.loadout = Some(id.into());
            selected.counter_loadout = selected.loadout.clone();
        } else if deficits.is_empty() && !quotas.iter().any(|t| t.2 == 3) {
            if let Some(&best) = composites.iter().min_by(|a, b| a.partial_cmp(b).unwrap()) {
                if candidates[3].first().is_none_or(|x| best < (x.0, x.1)) {
                    selected.loadout = Some(best.1.into());
                }
            }
        }
        // Only projected counts can exceed the native object counter.
        let mut counts = HashMap::<String, i64>::new();
        let mut append = |reg: &str, q: usize, ceiling: Option<i64>, value: f64| {
            let batches = &mut selected.budget[q];
            if batches.last().is_some_and(|b| b.count.is_none()) {
                return;
            }
            let mut end = ceiling;
            let native = i64::from(w.by(reg).unwrap().build_limit);
            if native > 0 {
                end = Some(native.min(end.unwrap_or(native)));
            }
            for cap in limits(reg) {
                let Some(cap) = cap else { return };
                end = Some(cap.min(end.unwrap_or(cap)));
            }
            let count = end.map(|limit| {
                let current = counts.get(reg).copied().unwrap_or_else(|| i64::from(n(&own, reg)));
                (limit - current).max(0)
            });
            if count == Some(0) {
                return;
            }
            batches.push(Choice {
                reg: reg.into(),
                value,
                count,
            });
            if let Some(k) = end {
                counts.insert(reg.into(), k);
            }
        };
        for ((_, _, reg), target, q) in quotas {
            append(reg, q, Some(i64::from(target)), 1.);
        }
        for (reg, target, q) in deficits {
            append(reg, q, Some(target), 1.);
        }
        let penalties: HashMap<_, _> = books
            .listener
            .production
            .rows(&w.catalog.countries, nation, all)
            .into_iter()
            .map(|r| (r.unit.as_str(), r.penalty))
            .collect();
        for (q, rows) in candidates.into_iter().enumerate() {
            for (_, reg, value) in rows {
                let penalty = penalties.get(reg).copied().unwrap_or_default();
                let end = if penalty > 0. && !fighter(reg) {
                    let target = self.targets.get(reg).copied().unwrap_or_default();
                    let score = value + penalty * f64::from((n(&self.own, reg) - target).max(0));
                    Some(i64::from(target).saturating_add((score / penalty).ceil() as i64))
                } else {
                    None
                };
                append(reg, q, end, value);
            }
        }
        if let Some(left) = remaining {
            selected.cap(left);
        }
        selected
    }
}

impl Brain {
    pub(super) fn refresh_units(&mut self, v: &mut View, intent: Intent) {
        let pressure = self.choose_units(v, intent);
        if v.books.listener.mining.needs_inventory() {
            if let Some(n) = pressure {
                v.facts.vars.insert("SurvivalPressure", n);
            } else {
                v.facts.vars.remove("SurvivalPressure");
            }
        }
    }
    fn needs_replacement(&self, v: &View) -> bool {
        !self.expansion.relocating() && !v.own.iter().any(|o| {
            v.w.yard(v.w.name(o)) || v.w.mcv(v.w.name(o)) && !o.deployed
        })
    }
    // A selection carried over to a newer snapshot can outlive the loss
    // of a base. Retire only the explicit replacement and its estimate.
    // A scored MCV remains an ordinary production choice.
    fn retire_replacement(&mut self, v: &View) {
        if !matches!(self.production.current, Some((_, Intent::Replace(true), _, _)))
            || self.needs_replacement(v)
        {
            return;
        }
        if let Some((_, intent, _, _)) = &mut self.production.current {
            *intent = Intent::Replace(false);
        }
        for q in 2..6 {
            if self.production.orders[q].as_ref().is_some_and(|t| v.w.mcv(&t.reg)) {
                self.production.orders[q] = None;
            }
            self.production.budget[q].retain(|t| !v.w.mcv(&t.reg));
        }
    }
    pub(super) fn choose_units(&mut self, v: &View, intent: Intent) -> Option<f64> {
        let intent = match intent {
            Intent::Replace(true) => Intent::Replace(self.needs_replacement(v)),
            other => other,
        };
        self.reaction.production_refresh=Some(v.f);
        let orders = Queued::current(v, self);
        let cash = v.facts.vars.get("CashAfterT").copied();
        let mut inputs = Inventory::observe(v, self, cash);
        let pressure = if v.books.listener.mining.needs_inventory() {
            inputs.refresh_miners(&v.h.faction, &mut self.mining)
        } else {
            None
        };
        let all = all_tech(v);
        let mut ev = Evaluation::refresh(&inputs, &v.h.faction, all);
        self.fighters.evaluated(&ev);
        if let Some(ScoutTask::Request(reg)) = v.snap.scout {
            // The ordinary queue still resolves counters, miner deficits,
            // factory eligibility, tech checks and the opening cash reserve.
            if intent == Intent::Normal {
                ev.promote_scout(reg, &orders.all);
            }
        }
        let remaining = if yes(get(&v.books.cfg.tactical, "Maneuver", "StageJumpjets")) {
            self.jumpjet.remaining(
                (v.snap.s.economy_session_id, v.h.self_),
                v.f,
                n(&orders.all, "JUMPJET"),
                ev.bands.as_deref().unwrap_or_default(),
            )
        } else {
            self.jumpjet.active = false;
            None
        };
        let miner = v.roles()[6];
        self.waiting_miner = self.rescue.funding || n(&orders.all, miner) > 0
            || v.w.ident.deployed(miner).is_some_and(|station|n(&orders.all,station)>0)
            || self
                .mining
                .target
                .is_some_and(|target| i64::from(n(&ev.own, miner)) < target);
        self.production = ev.choose(
            v.w,
            &v.h.faction,
            all,
            &self.mining,
            &orders.regular,
            intent,
            remaining,
            |t| v.unit_eligible(t),
        );
        self.production.current = Some((v.f, intent, cash, remaining));
        self.production.own_recipes=ev.own;
        self.production.pending_recipes=orders.regular;
        self.counter_targets = ev.targets;
        pressure
    }
    pub(super) fn selected_recovery_miner(&self,f:u32,reg:&str)->bool{
        self.production.current.is_some_and(|(at,intent,_,_)|at<f&&intent==Intent::Miners)
            &&self.production.orders[3].as_ref().is_some_and(|choice|choice.reg==reg)
    }
    pub(crate) fn production_tick(&self, f: u32) -> bool {
        self.production.current.is_some_and(|c| c.0 == f)
    }
    pub(crate) fn production_trace(&self, f: u32) -> Option<serde_json::Value> {
        use serde_json::json;
        let (_, intent, cash, remaining) = self.production.current.filter(|c| c.0 == f)?;
        let mut selection = json!({});
        let mut budget = json!({});
        for q in 2..6 {
            if let Some(order) = &self.production.orders[q] {
                selection[q.to_string()] = json!([order.reg, order.value]);
            }
            if !self.production.budget[q].is_empty() {
                budget[q.to_string()] = json!(self.production.budget[q]
                    .iter()
                    .map(|b| (&b.reg, b.value, b.count))
                    .collect::<Vec<_>>());
            }
        }
        Some(
            json!({"f":f,"seat":self.id,"intent":format!("{intent:?}"),"cash":cash,"jj":remaining,"orders":selection,
            "cash_inputs":self.cash.inputs(),"defense":self.defenses.trace(),
            "cash_model":[self.cash.forecast.money,self.cash.forecast.after,self.cash.forecast.low,self.cash.forecast.first,self.cash.forecast.gap,
                self.cash.forecast.income,self.cash.forecast.desired,self.cash.forecast.actual,self.cash.forecast.observed_income,self.cash.forecast.observed_spend,
                self.cash.forecast.unexplained,self.cash.forecast.confidence,self.cash.forecast.source,self.cash.forecast.income_rate,self.cash.forecast.spend_rate,
                self.cash.forecast.provisional,self.cash.forecast.parallel],
            "budget":budget,"load":self.production.loadout,"priority":self.production.counter_loadout,
            "target":self.mining.target,"miner_pending":self.waiting_miner,"fighter":self.fighters.trace(),"limits":self.mining.limits,
            "reserved":self.operations.members,"counter":self.counter_targets.iter().collect::<BTreeMap<_,_>>()}),
        )
    }
    pub(super) fn unit_refresh_allowed(v:&View,p:&mut Plan)->bool{
        if task_book::enabled_setting(v).is_some(){return true}
        p.unit_setting_error=true;
        false
    }
    // Both ordinary and task orders may be acknowledged in a later band.
    pub(super) fn start_selected_unit(&mut self, v: &View, t: &Type, p: &mut Plan) -> bool {
        if !self.start(v, t, p) {
            return false;
        }
        if t.reg_id == "JUMPJET" {
            self.jumpjet.pending_cap = Some(self.jumpjet.active);
        }
        true
    }
    pub(super) fn submit_units(&mut self, v: &View, p: &mut Plan, busy: &[bool; 6]) {
        self.retire_replacement(v);
        // Also protect a submission made from an already selected queue.
        if p.schedule_error.is_some()||!Self::unit_refresh_allowed(v,p){return}
        for order in p.orders.iter().filter(|o| o.op == 1) {
            let ty = &v.w.types[&order.target];
            let q = queue(ty);
            if q >= 2 {
                let choice = Choice::one(&ty.reg_id, 1.);
                self.production.orders[q] = Some(choice.clone());
                self.production.budget[q] = vec![choice];
            }
        }
        for q in [3, 2, 4, 5] {
            if busy[q] {
                continue;
            }
            let Some(t) = self.production.orders[q]
                .as_ref()
                .and_then(|choice| v.w.producible(&choice.reg))
            else {
                continue;
            };
            if v.w.mcv(&t.reg_id) && matches!(self.production.current, Some((_, Intent::Replace(false), _, _))) {
                continue;
            }
            // An intervening choice can replace the score winner. Recheck
            // the selected type before submitting it and keeping its cost.
            if !self.production.permits(&t.reg_id) {
                self.production.orders[q] = None;
                self.production.budget[q].clear();
                continue;
            }
            self.start_selected_unit(v, t, p);
        }
        p.orders.sort_by_key(|o| {
            if o.op == 1 {
                match queue(&v.w.types[&o.target]) {
                    3 => 1,
                    2 => 2,
                    4 => 3,
                    5 => 4,
                    _ => 0,
                }
            } else {
                0
            }
        });
    }
}

#[cfg(test)]
pub(super) fn captive26_inventory(v:&View,b:&Brain)->[i32;4]{
    let ini=Inventory::observe(v,b,None);
    ["HTNK","LTNK","TELE","YURI"].map(|reg|ini.facts.count(reg))
}
#[cfg(test)]
#[path = "production_tests.rs"]
mod tests;

#[test]
fn only_one_opening_scout_can_relax_the_combat_dog_cap() {
    for (reg, limit, have, queued, expected) in [
        ("DOG", Some(0), 0, 0, Some(1)),
        ("ADOG", Some(0), 0, 0, Some(1)),
        ("DOG", Some(3), 0, 0, Some(3)),
        ("DOG", None, 0, 0, None),
        ("DOG", Some(0), 1, 0, Some(0)),
        ("DOG", Some(0), 0, 1, Some(0)),
        ("SCHP", Some(0), 0, 0, Some(0)),
    ] {
        let mut ev = Evaluation::default();
        ev.limits.insert(reg.into(), limit);
        ev.own.insert(reg.into(), have);
        ev.promote_scout(reg, &Counts::from([(reg.into(), queued)]));
        assert_eq!(ev.limits[reg], expected, "{reg} {have} {queued}");
        assert_eq!(ev.scores.contains_key(reg), have + queued == 0);
    }
}

#[cfg(test)] impl Inventory<'_>{pub(super) fn aa_for_test(&self)->f64{self.facts.var("NearestEnemyAntiAirValue")}}
