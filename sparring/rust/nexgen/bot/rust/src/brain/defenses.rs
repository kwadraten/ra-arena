//! DefenseDirector: the native combat queue is independent of the regular
//! construction queue. A paid reserve is owned by a particular product.
use super::ground::{gap, raw};
use super::*;
use indexmap::IndexMap;
use task_book::id;

type Key = (u32, u32);
#[derive(Default, Debug, Clone)]
struct Signals {
    values: HashMap<&'static str, f64>,
    threats: HashMap<&'static str, Key>,
    closest: Option<(f64, u32, Option<i32>)>,
}
impl Signals {
    fn set(&mut self, name: &'static str, x: bool) {
        self.values.insert(name, if x { 1. } else { 0. });
    }
    fn active(&self, k: &str) -> bool {
        self.values.get(k).is_some_and(|n| *n != 0.)
    }
    fn target(&self, conditions: &str) -> Option<Key> {
        conditions
            .split(',')
            .rev()
            .map(str::trim)
            .find_map(|k| self.threats.get(k).copied().filter(|_| self.active(k)))
    }
}
// Reject only points outside the enclosing square. Keep duplicate buildings
// and their original order for exact distance, land routes and tie breaking.
#[inline]
fn near_main(a:(f64,f64),b:(f64,f64),radius:f64)->bool{
    let bound=radius*256.;
    let dx=(a.0-b.0).abs();
    let dy=(a.1-b.1).abs();
    (dx<=bound&&dy<=bound)||!dx.is_finite()||!dy.is_finite()
}

fn sensors(v: &View, targets: &[u32], walls: bool) -> Result<Signals> {
    sensor_inputs(v, targets, walls,
        |u, b, radius| directions::threat_route(v, u, b, radius),
        |friends, enemies| directions::defense_forecast(v, friends, enemies))
}

fn sensor_inputs<'a>(
    v: &View<'a>, targets: &[u32], walls: bool,
    mut route: impl FnMut(&'a Object, &'a Object, f64) -> f64,
    mut forecast: impl FnMut(Vec<&'a Object>, Vec<&'a Object>) -> Result<Option<i32>>,
) -> Result<Signals> {
    let mut s = Signals::default();
    let w = v.w;
    let cfg = &v.books.cfg.defense;
    let nation = &v.h.faction;
    let players = v
        .snap
        .s
        .houses
        .iter()
        .filter(|h| situation::diplomatic_enemy(v.h, h))
        .collect::<Vec<_>>();
    s.set(
        "FrenchOrYuriEnemy",
        players
            .iter()
            .any(|h| matches!(h.faction.as_str(), "French" | "YuriCountry")),
    );
    for n in [
        "HomeLosing",
        "UnhandledIntruder",
        "NavalBombardmentLosing",
        "EnemyMobileAirValue",
    ] {
        s.set(n, false);
    }
    if w.seas.land.is_empty() && w.seas.water.is_empty() {
        return Ok(s);
    }
    let all = production::all_tech(v);
    let yuri = all || nation == "YuriCountry";
    let radius = if yuri { 20. } else { 15. };
    let own = v
        .own
        .iter()
        .copied()
        .filter(|b| b.object_type == 6)
        .collect::<Vec<_>>();
    let main = own
        .iter()
        .copied()
        .filter(|b| !defense(&w.types[&b.pointer_technotypeclass]))
        .collect::<Vec<_>>();
    let base = get(&v.books.cfg.tactical, "Maneuver", "BaseRadius")
        .parse::<f64>()
        .unwrap_or(6.);
    let home = |u: &Object| {
        own.iter().any(|b| {
            clearance::bounds_distance(raw(u), point(b), w.size(b.pointer_technotypeclass)) <= base
        })
    };
    let opt = |key: &str, default: &'static str| {
        cfg.get("Settings")
            .and_then(|r| r.get(key))
            .map_or(default, String::as_str)
    };
    let air = opt("MobileAir", "JUMPJET,DISK,SCHP");
    s.values.insert(
        "EnemyMobileAirValue",
        v.enemy
            .iter()
            .filter(|u| air.split(',').any(|n| n == w.name(u)))
            .map(|u| w.types[&u.pointer_technotypeclass].cost as f64)
            .sum(),
    );
    let mut handled: HashSet<_> = v
        .own
        .iter()
        .filter(|o| o.object_type != 6)
        .map(|o| o.target_object)
        .collect();
    handled.extend(targets);
    let visible: HashMap<_, _> = v
        .enemy
        .iter()
        .copied()
        .map(|o| (o.pointer_self, o))
        .collect();
    let mut closest = None;
    for g in &v.snap.troops.list {
        if targets.contains(&g.id) {
            handled.extend(&g.members);
        }
        if g.domain != 1 {
            continue;
        }
        for u in g.members.iter().filter_map(|p| visible.get(p).copied()) {
            let from=raw(u);
            for b in &main {
                let at=raw(b);
                if !near_main((from.0 as f64,from.1 as f64),(at.0 as f64,at.1 as f64),radius)||gap(from,at)>radius {
                    continue;
                }
                let d = route(u, b, radius);
                if d <= radius && closest.is_none_or(|(best, _, _)| d < best) {
                    closest = Some((d, g, u));
                }
            }
        }
    }
    if yuri {
        s.set("HomeSeverelyLosing", false);
    }
    if let Some((d, g, u)) = closest {
        let friends = v
            .own
            .iter()
            .copied()
            .filter(|o| o.object_type != 6 && home(o))
            .collect::<Vec<_>>();
        // WorldModel keeps a known non-limbo unit on the house roster
        // during the last snapshot before removal. With no live defenders
        // this is unknown strength, distinct from no home units at all.
        let empty = friends.is_empty() && !v.snap.s.objects.iter().any(|o|
            o.pointer_house==v.h.self_ && o.object_type!=6 && !o.in_limbo &&
            w.types.contains_key(&o.pointer_technotypeclass) && home(o));
        let grade = if friends.is_empty() {
            None
        } else {
            let foes = g
                .members
                .iter()
                .filter_map(|p| visible.get(p).copied())
                .collect();
            forecast(friends, foes)?
        };
        s.closest = Some((d, g.id, grade));
        s.set("HomeLosing", empty || matches!(grade, Some(-1 | -2)));
        s.threats.insert("HomeLosing", id(u));
        if yuri {
            for k in ["HomeSeverelyLosing", "HomeLosingWithoutSensor"] {
                s.threats.insert(k, id(u));
            }
            s.set("HomeSeverelyLosing", empty || grade == Some(-2));
        }
    }
    let thieves = opt(
        "Infiltrators",
        "ENGINEER,SENGINEER,YENGINEER,GHOST,TANY,SPY",
    );
    let mut theft = HashSet::new();
    for obj in &v.snap.s.objects {
        let host = visible.get(&obj.transporter);
        if host.is_none() && !visible.contains_key(&obj.pointer_self) {
            continue;
        }
        let role = w.name(obj);
        if !thieves.split(',').any(|t| t == role) {
            continue;
        }
        if let Some(t) = host {
            if !matches!(role, "TANY" | "GHOST") || matches!(w.name(t), "FV" | "BFRT") {
                theft.insert(t.pointer_self);
            }
        } else {
            theft.insert(obj.pointer_self);
        }
    }
    let possible = || {
        v.enemy.iter().copied().filter(|o| {
            o.object_type != 6
                && !handled.contains(&o.pointer_self)
                && (w.name(o) == "DESO" || theft.contains(&o.pointer_self))
        })
    };
    let near = |u: &&Object| {
        own.iter()
            .map(|b| gap(raw(u), raw(b)).to_bits())
            .min()
            .unwrap_or(u64::MAX)
    };
    if let Some(u) = possible().filter(|o| home(o)).min_by_key(near) {
        s.set("UnhandledIntruder", true);
        s.threats.insert("UnhandledIntruder", id(u));
    }
    if yuri {
        let target = possible()
            .filter(|o| {
                theft.contains(&o.pointer_self)
                    && own.iter().any(|b| {
                        gap(raw(o), raw(b)) <= 22. && directions::threat_route(v, o, b, 20.) <= 20.
                    })
            })
            .min_by_key(near);
        s.set("UnhandledTheft20", target.is_some());
        if let Some(u) = target {
            s.threats.insert("UnhandledTheft20", id(u));
        }
        let y = players
            .iter()
            .filter(|h| h.faction == "YuriCountry")
            .map(|h| h.self_)
            .collect::<HashSet<_>>();
        s.values.insert("YuriEnemies", y.len() as f64);
        s.values.insert(
            "YuriEnemyRatio",
            y.len() as f64 / players.len().max(1) as f64,
        );
        s.set("WallTarget", walls);
        s.set(
            "HomeLosingWithoutSensor",
            s.active("HomeLosing") && !own.iter().any(|b| w.name(b) == "NAPSIS"),
        );
        s.set(
            "EnemyMutatorCommitted",
            v.snap
                .s
                .objects
                .iter()
                .any(|u| u.health > 0 && y.contains(&u.pointer_house) && w.name(u) == "YAGNTC"),
        );
        if all && closest.is_some_and(|(d, _, _)| d > 15.) {
            s.set("HomeLosing", false);
        }
    }
    if !v.sea_enemies.is_empty() {
        let group = |owner: u32| {
            v.snap
                .allies
                .teams
                .iter()
                .find(|g| g.contains(&owner))
                .cloned()
                .unwrap_or_else(|| vec![owner])
        };
        let teams = point_order::owners(&v.sea_enemies).map(|p| {
            let mut members = group(p);
            members.sort_unstable();
            members.dedup();
            members
        }).collect::<Vec<_>>();
        let distance = |team: &&[u32]| {
            v.enemy
                .iter()
                .filter(|b| b.object_type == 6 && team.contains(&b.pointer_house))
                .map(near)
                .min()
                .unwrap_or(u64::MAX)
        };
        if let Some(team) = point_order::teams(&teams).min_by_key(distance) {
            let ships = v
                .enemy
                .iter()
                .copied()
                .filter(|u| {
                    u.object_type != 6 && u.movement_domain == 2 && team.contains(&u.pointer_house)
                })
                .collect::<Vec<_>>();
            let guns = opt("NavalBombardment", "BSUB,DRED,CARRIER");
            let bombard = ships
                .iter()
                .any(|o| guns.split(',').any(|n| n == w.name(o)));
            let ours = group(v.h.self_);
            let friends = v
                .snap
                .s
                .objects
                .iter()
                .filter(|u| {
                    live(u)
                        && u.object_type != 6
                        && u.movement_domain == 2
                        && ours.contains(&u.pointer_house)
                })
                .collect::<Vec<_>>();
            let empty = friends.is_empty();
            let grade = if empty || ships.is_empty() {
                None
            } else {
                forecast(friends, ships)?
            };
            s.set(
                "NavalBombardmentLosing",
                bombard && (empty || matches!(grade, Some(-1 | -2))),
            );
        }
    }
    Ok(s)
}
#[cfg(test)]
#[path = "defense_tests.rs"]
mod tests;

impl<'a> View<'a> {
    pub(super) fn defenses(&self) -> IndexMap<&'a str, &'a str> {
        let w = self.w;
        let mut merged = IndexMap::new();
        if !yes(get(&self.books.cfg.defense, "Settings", "Enabled")) {
            return merged;
        }
        let registry = &w.catalog.countries;
        let country = self.h.faction.as_str();
        for nation in std::iter::once(country).chain(
            registry
                .names
                .keys()
                .map(String::as_str)
                .filter(|&n| production::all_tech(self) && n != country),
        ) {
            let mut local = IndexMap::new();
            let side = registry.side(nation).filter(|&s| s != nation);
            let known = registry.names.contains_key(nation);
            for source in [Some("Default"), side, known.then_some(nation)]
                .into_iter()
                .flatten()
            {
                for name in &self.books.listener.defense_names {
                    if let Some((prefix, key)) = name.split_once('.') {
                        if prefix == source {
                            local.insert(key, name.as_str());
                        }
                    }
                }
            }
            for (k, name) in local {
                merged.entry(k).or_insert(name);
            }
        }
        merged
    }
    pub(super) fn buildable(&self, t: &Type) -> bool {
        if t.tech_level < 0 {
            return false;
        }
        if production::all_tech(self) && !self.h.current_player {
            t.tech_level <= self.snap.s.tech_level
                && t.build_limit != 0
                && (t.build_limit < 0
                    || t.build_limit == i32::MAX
                    || self.facts.count(&t.reg_id) < t.build_limit)
        } else {
            self.prerequisites(t)
        }
    }
}
#[derive(Default, Debug)]
struct LandCheck {
    ground:u64,
    buildings: layout::Signature,
    revision: u64,
    enemies: Vec<u32>,
    hits: HashMap<u64, bool>,
}
impl LandCheck {
    fn within(&mut self, v: &View, limit: f64) -> bool {
        let opponents = v
            .snap
            .s
            .houses
            .iter()
            .filter(|h| !matches!(h.name.as_str(),"Neutral"|"Special")
                && !matches!(h.faction.as_str(),"Neutral"|"Special") && directions::hostile(v.h,h))
            .map(|h| h.self_)
            .collect::<Vec<_>>();
        if self.ground!=v.w.ground.revision || self.buildings != v.w.buildings
            || self.revision != v.w.spec_revision
            || self.enemies != opponents
        {
            self.buildings.clone_from(&v.w.buildings);
            self.ground=v.w.ground.revision;
            self.revision = v.w.spec_revision;
            self.enemies = opponents;
            self.hits.clear();
        }
        *self
            .hits
            .entry(limit.to_bits())
            .or_insert_with(|| directions::tower_distance(v, limit))
    }
}
struct Context<'a, 'b> {
    view: &'b View<'a>,
    land: &'b std::cell::RefCell<LandCheck>,
    x: &'b Facts<'a>,
    table: production::Inventory<'a>,
}
impl formula::Inputs for Context<'_, '_> {
    fn variable(&self, k: &str) -> Option<f64> {
        self.x
            .vars
            .get(k)
            .copied()
            .or_else(|| self.table.variable(k))
            // score_dsl treats an unknown numeric term as zero.
            .or(Some(0.))
    }
    fn invoke(&self, k: &str, args: &[formula::Value]) -> Option<f64> {
        if let ("EnemyBuildingsWithinLand", [radius]) = (k, args) {
            return Some(self.land.borrow_mut().within(self.view, radius.numeric()?) as u8 as f64);
        }
        self.table.invoke(k, args)
    }
}
fn broke(v: &View) -> bool {
    let funds = v.h.available_money.max(v.h.money);
    funds <= 0
        || v.snap.s.factories.iter().any(|f| {
            f.owner == v.h.self_
                && f.object != 0
                && f.on_hold
                && !f.is_suspended
                && f.progress_timer < 54
                && f.balance.div_euclid(54 - f.progress_timer) > funds
        })
}
#[derive(Default, Debug)]
pub(super) struct Director {
    stamp: Option<(u64, u32, u32)>,
    signals: Signals,
    targets: Vec<u32>,
    scores: IndexMap<u32, f64>,
    caps: HashMap<(u32, bool), i32>,
    pulls: HashMap<String, f64>,
    reserves: IndexMap<u32, f64>,
    invalid_bases: IndexMap<u32, String>,
    reserve_error: Option<u32>,
    bad_policy: bool,
    releases: HashMap<u32, Key>,
    normal: Option<u32>,
    tie_draw: Option<economy::BuildingDraw>,
    reserve: Option<u32>,
    selected: Option<u32>,
    pub(super) held: Option<u32>,
    identity: Option<Key>,
    cancel: Option<u32>,
    cancelling: Option<(u32, Key, u32)>,
    // The reference waits for the result of a discretionary sale before
    // authorizing another one against the same house's shortage.
    pub(super) pending_idle: Option<(Key, u32)>,
    last: Option<u32>,
    shortfall: bool,
    blocked: bool,
    temporary: HashMap<Key, Key>,
    idle: HashSet<String>,
    published: Option<(u32, Key, Key)>,
    land: std::cell::RefCell<LandCheck>,
    problem: Option<String>,
}
// Cap is compared only to a nonnegative object count. Saturate outside
// the count range, while still validating every decimal digit.
fn defense_cap(text:&str)->Result<Option<i32>>{
    if text.is_empty(){return Ok(None)}
    let raw=text.trim();
    if let Ok(n)=raw.parse::<i32>(){return Ok(Some(n))}
    let invalid=||anyhow::anyhow!("invalid literal for int() with base 10: '{text}'");
    let mut digits=0usize;
    let mut valid=false;
    let mut value=0i32;
    for c in raw.strip_prefix(['+','-']).unwrap_or(raw).chars(){
        if c=='_'&&valid{valid=false;continue}
        let n=crate::config::decimal_digit(c).ok_or_else(invalid)?;
        digits+=1;
        if digits>4300{return Err(invalid())}
        value=value.saturating_mul(10).saturating_add(n as i32);
        valid=true;
    }
    if !valid{return Err(invalid())}
    Ok(Some(if raw.starts_with('-'){-value}else{value}))
}
#[test]
fn defense_cap_requires_an_integer(){
    assert_eq!(defense_cap("").unwrap(),None);
    for (s,n) in [("-３",-3),("+0_2",2),("2147483648",i32::MAX),("０",0)]{
        assert_eq!(defense_cap(s).unwrap(),Some(n));
    }
    for text in [" ","_2","2_","1.0","wrong","0__2","-","1e3"]{assert!(defense_cap(text).is_err());}
}
impl Director {
    fn refresh(&mut self, v: &mut View, b: &Brain) -> Result<()> {
        let now = (v.snap.s.economy_session_id, v.h.self_, v.f);
        if !matches!(self.stamp,Some((s,h,f)) if now.0==s&&now.1==h&&f<=v.f) {
            *self = Self::default();
        }
        self.stamp = Some(now);
        self.targets = b.director.assigned().collect();
        let signals = sensors(v, &self.targets, !b.layout.walls.is_empty())?;
        self.score(v, b, signals)
    }
    fn clear_scores(&mut self){
        self.bad_policy=false;
        self.invalid_bases.clear();
        self.reserve_error=None;
        self.scores.clear();
        self.caps.clear();
        self.pulls.clear();
        self.reserves.clear();
        self.releases.clear();
        self.idle.clear();
        self.reserve = None;
        self.normal = None;
    }
    fn score(&mut self, v: &mut View, b: &Brain, signals: Signals) -> Result<()> {
        self.clear_scores();
        self.blocked = broke(v);
        self.shortfall = self.blocked
            || v.facts.var("CashGapT") > 0.
            || v.facts
                .vars
                .get("CashShortfallFrames")
                .is_some_and(|x| x.is_finite());
        self.signals = signals;
        v.facts.vars.extend(&self.signals.values);
        let cfg = &v.books.cfg.defense;
        if let Some(flag)=cfg.get("Settings").and_then(|row|row.get("Enabled")){
            if !yes(flag)&&!matches!(flag.to_ascii_lowercase().as_str(),"no"|"false"|"0"|"off"){
                self.bad_policy=true;
                anyhow::bail!("Not a boolean: {flag}");
            }
        }
        let entries = v.defenses();
        if entries.is_empty() {
            return Ok(());
        }
        let context = Context {
            view: v,
            land: &self.land,
            x: &v.facts,
            table: production::Inventory::observe(v, b, v.facts.vars.get("CashAfterT").copied()),
        };
        let mut pulls = IndexMap::<(&str, &str), f64>::new();
        let ready = !v.w.seas.land.is_empty() || !v.w.seas.water.is_empty();
        for (key, name) in entries {
            let row = &cfg[name];
            let option = |k: &str| row.get(k).map_or("", String::as_str);
            let value = |k: &str| row.get(k).map_or(Some(0.), |s| crate::config::setting_float(s).ok());
            let release = option("Release");
            // Release uses a missing-key default of true. Bonus uses
            // score_dsl.eval_condition, where unknown words are false.
            let condition=|src:&str|{
                let text=src.trim();
                text.is_empty()||formula::Expr::compile(text).ok()
                    .and_then(|expr|expr.evaluate(&context)).is_some_and(|x|x!=0.)
            };
            let tests = || {
                option("Bonus")
                    .split(';')
                    .filter(|q| !q.trim().is_empty())
                    .map(|q| {
                        let (expr, n) = q.rsplit_once(':')?;
                        let active = condition(expr);
                        Some((active, n.trim()))
                    })
            };
            if self.blocked
                && ready
                && yes(option("SellWhenIdle"))
                && release
                    .split(',')
                    .map(str::trim)
                    .filter(|k| !k.is_empty())
                    .all(|k| v.facts.vars.get(k).is_some_and(|&x| x == 0.))
                && option("Bonus").split(';').filter(|q|!q.trim().is_empty())
                    .all(|q|!condition(q.rsplit_once(':').map_or(q,|(expr,_)|expr)))
            {
                self.idle.insert(key.to_owned());
            }
            let reg = key.strip_suffix('*').unwrap_or(key);
            let Some(t) = v.w.by(reg).filter(|t| defense(t)) else {
                continue;
            };
            let tp = t.pointer_self;
            let n = v
                .own
                .iter()
                .filter(|o| o.object_type == 6 && o.pointer_technotypeclass == tp)
                .count() as i32;
            let cap=match defense_cap(option("Cap")){
                Ok(n)=>n,
                Err(e)=>{self.clear_scores();self.bad_policy=true;return Err(e)}
            };
            if t.build_limit > 0 && n >= t.build_limit {
                continue;
            }
            let reserve=key.ends_with('*');
            if let Some(limit)=cap.filter(|&n|!reserve||n>0){
                self.caps.insert((tp,reserve),limit);
            }
            if reserve {
                if cap.is_some_and(|c| c > 0 && n >= c) {
                    continue;
                }
                // Keep the release target even when the score is malformed.
                // The model evaluates Base only for a buildable reserve.
                let base=value("Base").unwrap_or_else(||{
                    self.invalid_bases.insert(tp,format!("could not convert string to float: '{}'",option("Base")));
                    f64::NAN
                });
                self.reserves.insert(tp,base);
                if let Some(target) = self.signals.target(release) {
                    self.releases.insert(tp, target);
                }
                continue;
            }
            if cap.is_some_and(|c| n >= c) {
                continue;
            }
            let (Some(base), Some(feedback)) = (value("Base"), value("Feedback")) else {
                continue;
            };
            let Some(score) = tests().try_fold(base + feedback * n as f64, |a, x| {
                let (active, text) = x?;
                if active {
                    Some(a + text.parse::<f64>().ok()?)
                } else {
                    Some(a)
                }
            }) else {
                continue;
            };
            self.scores.insert(tp, score);
            if score > 0. && !v.buildable(t) {
                if let Some((goal, factor)) = option("Pull").split_once(',') {
                    if let Ok(r) = factor.trim().parse::<f64>() {
                        let group = row.get("PullGroup").map_or(reg, String::as_str);
                        let peak = pulls.entry((goal.trim(), group)).or_default();
                        *peak = peak.max(score * r);
                    }
                }
            }
        }
        for ((goal, _), n) in pulls {
            *self.pulls.entry(goal.to_owned()).or_default() += n;
        }
        self.choices(v);
        Ok(())
    }
    // A placement can finish between two sensor updates. Check the
    // physical count and the rule cap again before using a cached score.
    fn available(&self, v: &View, id:u32, reserve:bool) -> bool {
        let Some(t)=v.w.types.get(&id) else{return false};
        let n=v.facts.count(&t.reg_id);
        (t.build_limit<=0 || n<t.build_limit)
            && self.caps.get(&(id,reserve)).is_none_or(|&limit|n<limit)
            && v.buildable(t)
    }
    fn choices(&mut self, v: &View) {
        let best = |values: &IndexMap<u32, f64>, positive: bool| {
            let mut winner = None;
            for (&t, &score) in values {
                if (!positive || score > 0.)
                    && winner.is_none_or(|(_, x)| score > x)
                    && self.available(v,t,!positive)
                {
                    winner = Some((t, score));
                }
            }
            winner.map(|(t, _)| t)
        };
        let normal = best(&self.scores, true);
        let invalid=if self.shortfall||v.h.current_player{None}else{
            self.invalid_bases.keys().copied().find(|&tp|self.available(v,tp,true))
        };
        let reserve = if self.shortfall || v.h.current_player || invalid.is_some() {
            None
        } else {
            best(&self.reserves, false)
        };
        self.reserve_error=invalid;
        self.normal=normal;
        self.reserve=reserve;
    }
    pub(super) fn building_routes(&self, v:&View, limit:f64)->bool {
        self.land.borrow_mut().within(v,limit)
    }
    pub(super) fn pull(&self, reg: &str) -> f64 {
        self.pulls.get(reg).copied().unwrap_or(0.)
    }
    #[cfg(test)]
    pub(super) fn replay_reserve(&mut self,tp:u32,token:Key,target:Key){
        self.held=Some(tp);
        self.identity=Some(token);
        self.releases.insert(tp,target);
    }
    pub(super) fn release(&self, tp: u32) -> Option<Key> {
        self.releases
            .get(&tp)
            .copied()
            .filter(|target| !self.temporary.values().any(|seen| seen == target))
    }
    pub(super) fn may_place(&self, t: &Type, obj: Option<&Object>) -> bool {
        let tp = t.pointer_self;
        self.held != Some(tp)
            || self.cancel.is_none()
                && !self.shortfall
                && self.normal.is_none()
                && obj.is_none_or(|o| self.identity.is_none_or(|key| key == id(o)))
                && self.release(tp).is_some()
    }
    pub(super) fn intruder(&self) -> Option<Key> {
        self.signals.threats.get("UnhandledIntruder").copied()
    }
    fn forget(&mut self) {
        self.held = None;
        self.selected = None;
        self.identity = None;
        self.cancel = None;
        self.cancelling = None;
    }
    fn check(&mut self, v: &View, busy: bool, p: &mut Plan) {
        let Some(held) = self.held else { return };
        if self.bad_policy{return}
        for &(_, o, t) in &v.factories {
            if !defense(t) {
                continue;
            }
            if held != t.pointer_self || self.identity.is_some_and(|k| id(o) != k) {
                self.forget();
                return;
            }
            self.identity = Some(id(o));
            if self.normal == Some(held) && self.cancel.is_none() {
                self.forget();
                self.selected = Some(held);
                return;
            }
            // An invalid reserve score is not an instruction to cancel paid production.
            if self.normal.is_none()&&self.reserve_unavailable(){return}
            if self.normal.is_none() && self.reserve == Some(held) && self.cancel.is_none() {
                return;
            }
            // Python awaits the native reply before checking the retry timer.
            // A failed ring write never holds this slot.
            if self.cancelling.is_none() && self.cancel.is_none_or(|f| v.f.saturating_sub(f) >= 60) {
                self.cancel = Some(v.f);
                let mut q = Order::factory(v.h.array_index, t, 8);
                q.actor = o.pointer_self;
                q.x = o.unique_id as i32;
                p.orders.push(q);
            }
            return;
        }
        if !busy && self.last.is_none_or(|f| v.f > f) {
            self.forget();
        }
    }
    fn reserve_unavailable(&mut self)->bool{
        let Some(tp)=self.reserve_error else{return false};
        self.problem=self.invalid_bases.get(&tp).cloned();
        true
    }
    fn pick(&mut self, v: &View) -> Option<(u32, bool)> {
        if self.last == Some(v.f) {
            return None;
        }
        if !self.selected.is_some_and(|tp| {
            self.scores.get(&tp).is_some_and(|&n| n > 0.)
                && self.available(v,tp,false)
        }) {
            // Keep the order through power waits and placement retries. Draw
            // only once at the beginning of a new normal construction cycle.
            self.selected = self.normal.map(|first| {
                let score = self.scores[&first];
                let tied: Vec<_> = self.scores.iter().filter_map(|(&tp, &s)|
                    (s == score && self.available(v, tp, false)).then_some(tp)
                ).collect();
                if tied.len() < 2 { return first; }
                let draw = self.tie_draw.get_or_insert_with(|| economy::BuildingDraw::new(
                    v.snap.s.economy_session_id ^ 0x4445_4645_4e53_4500, v.h.array_index));
                tied[(draw.sample() * tied.len() as f64) as usize]
            });
        }
        if self.selected.is_none()&&self.reserve_unavailable(){return None}
        let choice = self
            .selected
            .map(|t| (t, false))
            .or_else(|| self.reserve.map(|t| (t, true)))?;
        self.last = Some(v.f);
        Some(choice)
    }
    pub(super) fn place_offered(&mut self, tp: u32, key: Key) {
        if let Some(target) = self.release(tp).filter(|_| self.held == Some(tp)) {
            self.published = Some((tp, key, target));
        }
    }
    pub(super) fn placed(&mut self, tp: u32, key: Key, ok: bool) {
        if let Some((_, _, target)) = self.published.filter(|&(t, k, _)| t == tp && k == key) {
            if ok {
                self.temporary.insert(key, target);
            }
            self.published = None;
        }
        if ok && self.selected == Some(tp) {
            self.selected = None;
        }
        if ok && self.held == Some(tp) && self.identity.is_none_or(|k| k == key) {
            self.forget();
        }
    }
    fn track(&mut self, v: &View, p: &mut Plan) {
        if !self.temporary.is_empty() {
            self.temporary.retain(|k, _| {
                // Track provenance across a non-limbo publication with zero
                // health or no map cell. Only live towers may be sold below.
                v.snap.index.get(&k.0).is_some_and(|o| {
                    o.object_type == 6 && id(o) == *k && o.pointer_house == v.h.self_
                        && !o.in_limbo && v.w.types.contains_key(&o.pointer_technotypeclass)
                })
                    || v.snap
                        .s
                        .factories
                        .iter()
                        .any(|f| f.owner == v.h.self_ && f.object == k.0)
            });
        }
        if !self.blocked
            || self.pending_idle.is_some()
            || v.h.current_player
            || self.idle.is_empty()
            || !broke(v)
            || self.stamp.is_none_or(|t| t.2 != v.f)
        {
            return;
        }
        let rows = v.defenses();
        for &b in &v.own {
            if b.object_type != 6
                || b.unique_id == 0
                || b.target_object != 0
                || matches!(b.current_mission, 1 | 18 | 19)
            {
                continue;
            }
            let reg = v.w.name(b);
            let key = if self.temporary.contains_key(&id(b)) || !rows.contains_key(reg) {
                format!("{reg}*")
            } else {
                reg.to_owned()
            };
            if !self.idle.contains(&key)
                // This is a veto, not an attack list. WorldModel keeps a
                // non-limbo enemy's target until its record disappears.
                || v.snap.s.objects.iter().any(|o| {
                    o.target_object == b.pointer_self && !o.in_limbo
                        && v.w.types.contains_key(&o.pointer_technotypeclass)
                        && v.snap.s.houses.iter().any(|h| {
                            h.self_ == o.pointer_house && situation::diplomatic_enemy(v.h, h)
                        })
                })
            {
                continue;
            }
            p.orders.push(Order {
                op: 5,
                actor: b.pointer_self,
                seat: v.h.array_index,
                kind: 2,
                x: b.unique_id as i32,
                y: b.health,
                ..Default::default()
            });
            break;
        }
    }
    pub(super) fn trace(&self) -> serde_json::Value {
        serde_json::json!({"frame":self.stamp.map(|x|x.2),"signals":self.signals.values,"assigned":self.targets,
            "closest":self.signals.closest,"threats":self.signals.threats,"scores":self.scores.iter().collect::<Vec<_>>(),"reserves":self.reserves.iter().collect::<Vec<_>>(),
            "normal":self.normal,"reserve":self.reserve,"held":self.held,"identity":self.identity,"selected":self.selected,
            "blocked":self.blocked,"short":self.shortfall,"releases":self.releases,"pulls":self.pulls,"idle":self.idle.iter().collect::<std::collections::BTreeSet<_>>(),"error":self.problem,
            "temporary":self.temporary.iter().collect::<Vec<_>>(),"cancel":self.cancel})
    }
}

impl Brain {
    pub(crate) fn defense_observation(&self, s: &GameState) -> bool {
        (self.settled
            || s.objects
                .iter()
                .any(|o| o.pointer_house == self.ptr && o.object_type == 6 && live(o)))
            && self.needs_defense(s)
            && s.houses
                .iter()
                .any(|h| h.self_ == self.ptr && controlled(h))
    }
    fn needs_defense(&self, s: &GameState) -> bool {
        let f = s.current_frame;
        self.defenses.stamp.is_none_or(|(game, h, t)| {
            s.economy_session_id != game || h != self.ptr || f < t || f - t >= 30
        })
    }
    pub(super) fn defense_state(&mut self, v: &mut View, p: &mut Plan, busy: bool) {
        if self.needs_defense(v.snap.s) {
            let mut d = std::mem::take(&mut self.defenses);
            d.problem = d.refresh(v, self).err().map(|e| format!("{e:#}"));
            d.track(v, p);
            self.defenses = d;
        } else {
            v.facts.vars.extend(&self.defenses.signals.values);
            self.defenses.choices(v);
        }
        if self.defenses.held.and_then(|id|v.w.types.get(&id))
            .is_some_and(|t|self.tasks.rush_target(v,&t.reg_id).is_some()){
            self.defenses.forget();
        }
        self.check_reserve(v,busy,p);
    }
    fn check_reserve(&mut self,v:&View,busy:bool,p:&mut Plan){
        // An accepted placement forgets this reserve. A rejection allows
        // a new check. Never cancel the product while that decision is pending.
        if !v.factories.iter().any(|&(_,o,t)|self.defenses.held==Some(t.pointer_self)
            &&self.layout.placing(o.pointer_self,o.unique_id,t.pointer_self)){
            self.defenses.check(v,busy,p);
        }
    }
    pub(super) fn defense_order(&mut self, v: &View, p: &mut Plan, busy: bool) {
        if busy
            || !yes(get(&v.books.cfg.defense, "Settings", "Enabled"))
            || self.expansion.packing_last(v)
            || !v
                .own
                .iter()
                .any(|o| o.object_type == 6 && v.w.yard(v.w.name(o)))
        {
            return;
        }
        let Some((tp, hold)) = self.defenses.pick(v) else {
            return;
        };
        let t = &v.w.types[&tp];
        if self.start(v, t, p) && hold {
            self.defenses.held = Some(tp);
            self.defenses.identity = None;
            self.defenses.cancel = None;
            self.defenses.cancelling = None;
        }
    }
    pub(super) fn cancel_sent(&mut self,q:Order,frame:u32){
        let d=&mut self.defenses;
        let k=(q.actor,q.x as u32);
        if d.held==Some(q.target)&&d.identity==Some(k){
            d.cancelling=Some((q.target,k,frame));
        }
    }
    pub(super) fn cancel_received(&mut self,r:&Receipt){
        let q=r.order;
        let d=&mut self.defenses;
        let k=(q.actor,q.x as u32);
        if d.cancelling!=Some((q.target,k,r.frame)){return}
        d.cancelling=None;
        if r.status==1&&d.held==Some(q.target)&&d.identity==Some(k){d.forget();}
    }
    pub(super) fn defense_received(&mut self, tp: u32, accepted: bool) {
        if !accepted && self.defenses.held == Some(tp) && self.defenses.identity.is_none() {
            self.defenses.forget();
        }
    }
}
