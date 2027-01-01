//! A captured derrick on a free island carries houses, and that island has as
//! much ore as the home one. The ore at home ends at twenty-five thousand
//! frames, and until now five workers stood idle from then on while the other
//! field was never touched. This module prices a refinery beside such a derrick
//! and sends the idle workers over: a chrono miner needs no boat to dock.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    investment::Investment,
    production::Production,
    rules::{Kind, Role},
    world::{Cell, Object, list, num, text},
};
use buro_tasks::Actor;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The worker transfer is the only actor proposal issued by this officer.
pub(crate) const AUTHOR: &str = "colony";

/// Cells around home whose ore the base mines itself.
const HOME: i32 = 26;
/// Cells between a derrick and a field that its refinery still serves.
pub(crate) const LAND: i32 = 20;
/// Cells around the middle of a field that belong to it.
const FIELD: i32 = 9;
/// Cells between a refinery and the field it works.
const DOCK: i32 = 16;
/// Credits that a worker brings home in ten thousand frames.
const WORK: i64 = 2_500;
/// Frames by which a purchase has to pay.
const AHEAD: i64 = 12_000;
/// Percent that the ore has to return of what the houses cost.
const RETURN: i64 = 130;
/// Ore below which a field is not worth a move.
const DREGS: i64 = 1_500;
/// Frames for a jump, and the number of failures that end the trials.
const JUMP: (u32, usize) = (480, 4);
/// Placement score of the chosen place. It outweighs the pull of home.
const PULL: i32 = 12_000;

fn near(p: Cell, q: Cell, r: i32) -> bool {
    p.d(q) <= r * r
}

/// Credits that a refinery on the other field adds. The new house brings one
/// more worker, and the ore at home ends sooner or later.
fn gain(workers: usize, home: i64, field: i64, risk: f64) -> i64 {
    let hauls = |n: usize| n as i64 * WORK * AHEAD / 10_000;
    let without = home.max(0).min(hauls(workers));
    let with = (home.max(0) + field.max(0)).min(hauls(workers + 1));
    ((with - without) as f64 * (1.0 - risk.clamp(0.0, 1.0))) as i64
}

/// Workers that belong over there: in proportion to the ore, and everybody
/// once the ore at home is gone.
fn share(workers: usize, home: i64, field: i64) -> usize {
    if field < DREGS {
        return 0;
    }
    if home < DREGS {
        return workers;
    }
    let n = (workers as i64 * field + (home + field) / 2) / (home + field);
    (n as usize).clamp(1, workers.max(1))
}

/// The same location test governs placement and confirmation.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Site {
    well: Cell,
    field: Cell,
}

impl Site {
    fn serves(self, at: Cell) -> bool {
        near(at, self.well, 10) && near(at, self.field, DOCK)
    }

    /// Only an explicit index for this type can rule out a location in
    /// advance. Older views and a current legal placement remain usable.
    fn available(self, t: &Turn, code: &str) -> bool {
        let mut index = list(t.w.view, "placeable")
            .iter()
            .filter(|row| text(row, "type") == code)
            .filter_map(|row| row["keys"].as_array())
            .peekable();
        index.peek().is_none()
            || index
                .flatten()
                .filter_map(buro_protocol::site)
                .any(|(x, y)| self.serves(Cell(x, y)))
            || t.w.offers.iter().any(|a| {
                a["kind"] == "place"
                    && text(a, "type") == code
                    && Cell::at(a).is_some_and(|at| self.serves(at))
            })
    }
}

/// A production receipt tells us which refinery completed. Only the
/// subsequent view can tell us whether it reached the intended field.
struct Project {
    code: String,
    sent: u32,
    site: Site,
}

#[derive(Clone, Default)]
pub struct Advice {
    /// The house that pays for itself beside `well`.
    pub need: Option<String>,
    site: Option<Site>,
    /// Fields across the water that a refinery of ours works.
    held: Vec<Cell>,
    report: Value,
}

impl Advice {
    pub fn diagnostic(&self) -> Value {
        self.report.clone()
    }

    /// Placement score, lower is better.
    pub fn bias(&self, code: &str, at: Cell) -> i32 {
        match (&self.need, self.site) {
            (Some(need), Some(site)) if need == code && site.serves(at) => pull(at, site.field),
            _ => 0,
        }
    }

    /// Urgent recovery can suspend purchases without changing the berth
    /// of a refinery already in production.
    pub fn request(&self, m: &Investment) -> Option<&str> {
        if m.imminent || m.selling || m.recovering().is_some() {
            None
        } else {
            self.need.as_deref()
        }
    }

    pub fn wants(&self, code: &str) -> bool {
        self.need.as_deref() == Some(code)
    }

    /// Whether this refinery has ore of its own when home has none.
    pub fn holds(&self, at: Cell) -> bool {
        self.held.iter().any(|&p| near(p, at, DOCK))
    }
}

/// The nearer to the ore the better, but not in the middle of it.
fn pull(at: Cell, field: Cell) -> i32 {
    -PULL + (at.d(field).isqrt() - 5).abs() * 200
}

/// A changing ore estimate can switch the richest field between decisions.
/// Check each worker against the destination it was actually sent to.
#[derive(Clone, Copy)]
struct Transfer {
    dock: Cell,
    field: Cell,
    sent: u32,
}

impl Transfer {
    fn arrived(self, u: Object) -> bool {
        near(u.pos, self.dock, DOCK + 4) || near(u.pos, self.field, DOCK)
    }
}

/// A conventional truck can still work another field on its own island.
/// Inter-island transfers need a teleporter and a compatible unloading pad.
fn can_move(t: &Turn, u: Object, dock: Object) -> bool {
    if !t.book.deposits_at(u.code, dock.code) {
        return false;
    }
    let gate = crate::knowledge::unloading_pad(t.book, dock.code, dock.pos);
    t.book.teleporter(u.code)
        || t.map.land_reachable(u.pos) == t.map.land_reachable(gate)
            && t.intel.directive.operation.connected(u.pos, gate)
}

#[derive(Default)]
pub struct Colony {
    proposed: Option<(Actor, Transfer)>,
    jumps: BTreeMap<Actor, Transfer>,
    failures: usize,
    next: u32,
    project: Option<Project>,
    /// A bad landing site must not hold up a different derrick.
    retry: BTreeMap<Cell, u32>,
}

/// All ore that is known, read once for all fields.
fn survey(t: &Turn) -> Vec<(Cell, i64)> {
    if t.policy.knobs.on("ore-memory") {
        return t.map.ore.iter().map(|(&p, &n)| (p, n)).collect();
    }
    t.w.samples()
        .filter(|(_, c)| c.kind == Some(5))
        .filter_map(|(p, c)| Some((p, c.ore?)))
        .collect()
}

/// Ore in view around a place.
fn ore(lots: &[(Cell, i64)], at: Cell, r: i32) -> i64 {
    let near = lots.iter().filter(|x| near(x.0, at, r));
    near.map(|x| x.1).sum()
}

/// Ore that the base mines itself.
fn home_ore(t: &Turn, lots: &[(Cell, i64)]) -> i64 {
    if t.policy.knobs.on("ore-memory") {
        crate::economy::harbour::stock(t)
    } else {
        ore(lots, t.w.home, HOME)
    }
}

/// Fields away from home with the ore that is left in them. The map book fills
/// in what nobody has seen yet.
fn fields(t: &Turn, lots: &[(Cell, i64)]) -> Vec<(Cell, i64)> {
    let listed = t.map.atlas.lodes.iter().copied();
    let seen = t.map.atlas.fields.iter().map(|f| (f.pos, 0));
    let mut out: Vec<(Cell, i64)> = vec![];
    for (p, prior) in listed.chain(seen) {
        if near(p, t.w.home, HOME) || out.iter().any(|x| near(x.0, p, FIELD)) {
            continue;
        }
        let left = ore(lots, p, FIELD);
        out.push(if t.policy.knobs.on("ore-memory") {
            (p, left + t.map.hidden_ore(p, prior))
        } else if t.map.has_observed_terrain(p) {
            (p, left)
        } else {
            (p, left.max(prior))
        });
    }
    out
}

fn refineries<'t, 'a>(t: &'t Turn<'_, 'a>) -> impl Iterator<Item = Object<'a>> + 't {
    let own = t.w.bases.iter().copied();
    own.filter(|b| t.book.kind(b.code) == Kind::Refinery)
}

/// Whether ore across the water is worth a boat before the usual time.
pub(crate) fn calls(t: &Turn, home: i64) -> bool {
    t.policy.knobs.on("ore-colony")
        && !t.map.atlas.lodes.is_empty()
        && gain(
            t.w.count_codes(t.book.codes_of_role(Role::Miner)),
            home,
            20_000,
            0.1,
        ) >= (2_000 + 900 + 500) * RETURN / 100
}

/// Ore around a derrick that no refinery of ours works yet.
pub(crate) fn ore_beside(t: &Turn, well: Cell) -> i64 {
    let worked = |p: Cell| refineries(t).any(|r| near(r.pos, p, DOCK));
    let lodes = t.map.atlas.lodes.iter();
    lodes
        .filter(|x| near(x.0, well, LAND) && !worked(x.0))
        .map(|x| x.1)
        .max()
        .unwrap_or(0)
}

impl Colony {
    /// What to build beside which derrick.
    pub fn advise(&self, t: &Turn, risk: impl Fn(Cell) -> f64) -> Advice {
        let mut advice = Advice::default();
        if !t.policy.knobs.on("ore-colony") || !crate::campaign::island::active(t) {
            return advice;
        }
        let lots = survey(t);
        let fields = fields(t, &lots);
        let docks: Vec<Cell> = refineries(t).map(|b| b.pos).collect();
        let works = |p: Cell| docks.iter().any(|&r| near(r, p, DOCK));
        advice.held = fields
            .iter()
            .filter(|x| x.1 >= DREGS && works(x.0))
            .map(|x| x.0)
            .collect();
        let home = home_ore(t, &lots);
        let workers = t.w.count_codes(t.book.codes_of_role(Role::Miner));
        // Keep the assigned site through the construction interval, when
        // neither a production offer nor a placement need be available.
        let code = self.project.as_ref().map(|p| p.code.clone()).or_else(|| {
            t.book
                .codes_of_kind(Kind::Refinery)
                .iter()
                .find(|&code| {
                    let underway = list(t.w.view, "production")
                        .iter()
                        .any(|q| text(q, "type") == code);
                    t.w.offers.iter().any(|o| {
                        text(o, "type") == code
                            && (o["kind"] == "place" || !underway && o["kind"] == "produce")
                    })
                })
                .cloned()
        });
        let Some(code) = code else {
            return advice;
        };
        let price = t.book.get(&code, "building", 0, None).price;
        let best = (t.w.bases.iter())
            .filter(|b| t.book.kind(b.code) == Kind::Oil && !near(b.pos, t.w.home, HOME))
            .flat_map(|b| fields.iter().map(move |f| (b.pos, *f)))
            .filter(|(well, f)| {
                let site = Site {
                    well: *well,
                    field: f.0,
                };
                near(*well, f.0, LAND)
                    && !works(f.0)
                    && !self.retry.contains_key(well)
                    && self
                        .project
                        .as_ref()
                        .map_or_else(|| site.available(t, &code), |p| p.site == site)
            })
            .map(|(well, f)| (gain(workers, home, f.1, risk(well)), well, f))
            .max_by_key(|x| (x.0, std::cmp::Reverse(x.1.d(x.2.0)), x.1));
        advice.report = json!({"home":home,"workers":workers,"held":advice.held.len(),
            "fields":fields.iter().map(|f|json!([f.0.0,f.0.1,f.1])).collect::<Vec<_>>(),
            "best":best.map(|x|json!([x.0,x.1.0,x.1.1,x.2.0.0,x.2.0.1])),"failures":self.failures,
            "pending": self.project.is_some(), "unavailable":self.retry.len()});
        // The price of a house that is paid for no longer counts.
        let pays = |x: &(i64, Cell, (Cell, i64))| {
            x.0 * 100 >= i64::from(price.max(1)) * RETURN
                || self.project.is_some() && x.2.1 >= DREGS
        };
        advice.site = best
            .filter(pays)
            .map(|(_, well, f)| Site { well, field: f.0 });
        advice.need = advice.site.map(|_| code);
        advice
    }

    /// A recommendation that did not make it to production reserves nothing.
    pub fn submitted(
        &mut self,
        t: &Turn,
        production: &Production,
        m: &Investment,
        tasks: &mut Activity,
    ) {
        // The ledger matches the exact encoded command in this view. A
        // competing command or an exhausted command budget reserves no pad.
        if let Some((id, trip)) = self.proposed.take()
            && trip.sent == t.w.frame
            && tasks.authors.get(&id) == Some(&AUTHOR)
        {
            self.jumps.insert(id, trip);
            self.next = t.w.frame.saturating_add(240);
            tasks.events.push("colony_jump");
        }
        let advice = &tasks.colony;
        if self.project.is_none()
            && let (Some(code), Some(site)) = (advice.request(m), advice.site)
            && production.submitted_at(code, t.w.frame)
        {
            self.project = Some(Project {
                code: code.into(),
                sent: t.w.frame,
                site,
            });
        }
    }

    fn reconcile(&mut self, t: &Turn, production: &Production, tasks: &mut Activity) {
        let now = t.w.frame;
        let owned = |well| {
            t.w.bases
                .iter()
                .any(|b| b.pos == well && t.book.kind(b.code) == Kind::Oil)
        };
        self.retry
            .retain(|&well, until| now < *until && owned(well));
        let Some(p) = self.project.as_ref() else {
            return;
        };
        if now < p.sent || !owned(p.site.well) {
            self.project = None;
            return;
        }
        if production.submitted_at(&p.code, p.sent) && now - p.sent < AHEAD as u32 {
            return;
        }
        // At submission the field was unserved. Neither an old refinery at
        // home nor a new one on the wrong side of the sea is a delivery.
        let built = production.receipt(&p.code, p.sent) == Some(true);
        if built && refineries(t).any(|r| r.code == p.code && p.site.serves(r.pos)) {
            tasks.events.push("colony_settled");
        } else {
            // A cancellation can clear soon. If the only place for the
            // product was at home, defer this site for one payout horizon.
            let wait = if built { AHEAD as u32 } else { 960 };
            self.retry.insert(p.site.well, now.saturating_add(wait));
            tasks.events.push(if built {
                "colony_misplaced"
            } else {
                "colony_interrupted"
            });
        }
        self.project = None;
    }

    fn observe_workers(&mut self, t: &Turn, tasks: &mut Activity) {
        let now = t.w.frame;
        self.jumps.retain(|&id, trip| {
            let Some(u) = t.ids.get(id) else {
                // A long teleport can break tracking. The new unit counts
                // toward staffing only at its observed position.
                return false;
            };
            if now < trip.sent
                || !refineries(t).any(|b| b.pos == trip.dock && t.book.deposits_at(u.code, b.code))
            {
                return false;
            }
            if trip.arrived(u) {
                tasks.events.push("colony_arrived");
            } else if now - trip.sent >= JUMP.0 {
                self.failures += 1;
                tasks.events.push("colony_failed");
            } else {
                tasks.occupied.insert(id);
                return true;
            }
            false
        });
    }

    /// Sends the workers over, one after the other.
    pub fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        production: &Production,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        if !t.policy.knobs.on("ore-colony") || !crate::campaign::island::active(t) {
            *self = Self::default();
            return;
        }
        self.proposed = None;
        self.reconcile(t, production, tasks);
        self.observe_workers(t, tasks);
        let now = t.w.frame;
        // Nothing to do before a refinery stands over there.
        if refineries(t).all(|b| near(b.pos, t.w.home, HOME)) {
            return;
        }
        let lots = survey(t);
        let rich: Vec<(Cell, i64)> = fields(t, &lots)
            .into_iter()
            .filter(|x| x.1 >= DREGS)
            .collect();
        let Some((dock, field, left)) = refineries(t)
            .filter(|b| !near(b.pos, t.w.home, HOME) && b.hp.unwrap_or(0) > 30)
            .filter_map(|b| {
                let f = rich.iter().filter(|x| near(x.0, b.pos, DOCK));
                f.max_by_key(|x| (x.1, x.0)).map(|x| (b, x.0, x.1))
            })
            .max_by_key(|x| (x.2, x.0.pos))
        else {
            return;
        };
        let workers: Vec<(Actor, Object<'a>)> = (t.ids.units.iter())
            .filter(|(_, u)| t.book.has_role(u.code, Role::Miner))
            .map(|(&id, &u)| (id, u))
            .collect();
        let trip = Transfer {
            dock: dock.pos,
            field,
            sent: now,
        };
        let danger =
            t.intel.targets.iter().any(|e| {
                e.enemy && e.danger > 0 && !e.miner && near(e.center(), dock.pos, FIELD + 3)
            });
        if now < self.next || self.failures >= JUMP.1 || danger {
            return;
        }
        let there = workers
            .iter()
            .filter(|(id, u)| {
                trip.arrived(*u) || self.jumps.get(id).is_some_and(|j| j.dock == trip.dock)
            })
            .count();
        let home = home_ore(t, &lots);
        if there >= share(workers.len(), home, left) {
            return;
        }
        let next = workers
            .iter()
            .filter(|(id, u)| !trip.arrived(*u) && !self.jumps.contains_key(id))
            .filter(|(id, u)| {
                !tasks.occupied.contains(id) && u.can("enter") && can_move(t, *u, dock)
            })
            // A loaded one unloads over there as well as at home.
            .min_by_key(|(id, u)| (num(u.raw, "cargo") != Some(0), *id));
        if let Some(&(id, u)) = next {
            out.push((196, Intent::Interact(u, "enter", dock)));
            tasks.occupied.insert(id);
            self.proposed = Some((id, trip));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_field_pays_when_the_first_one_ends() {
        let cost = 2_000 * RETURN / 100;
        assert!(gain(5, 40_000, 40_000, 0.1) < cost + 500, "enough at home");
        assert!(gain(5, 6_000, 20_000, 0.1) > 2 * cost);
        assert_eq!(gain(5, 0, 0, 0.1), 0, "nothing there either");
        assert!(gain(5, 0, 1_000, 0.0) <= 1_000);
        assert_eq!(gain(5, 0, 20_000, 1.0), 0, "it falls for certain");
    }

    #[test]
    fn workers_follow_the_ore() {
        assert_eq!(share(5, 0, 20_000), 5);
        assert_eq!(share(5, 20_000, 20_000), 3);
        assert_eq!(share(5, 60_000, 10_000), 1, "somebody has to go");
        assert_eq!(share(5, 0, DREGS - 1), 0);
        assert_eq!(share(0, 0, 20_000), 0);
    }

    #[test]
    fn the_refinery_goes_between_the_derrick_and_the_ore() {
        let (well, field) = (Cell(83, 136), Cell(93, 136));
        let a = Advice {
            need: Some("GAREFN".into()),
            site: Some(Site { well, field }),
            ..Advice::default()
        };
        let good = a.bias("GAREFN", Cell(87, 136));
        assert!(good < a.bias("GAREFN", Cell(78, 136)), "the far side");
        assert!(good < -5_000, "stronger than the pull of home");
        assert_eq!(a.bias("GAREFN", Cell(130, 100)), 0, "at home");
        assert_eq!(a.bias("GAPOWR", Cell(87, 136)), 0, "another house");
        assert_eq!(Advice::default().bias("GAREFN", Cell(87, 136)), 0);
    }

    #[test]
    fn a_refinery_with_ore_is_not_for_sale() {
        let a = Advice {
            held: vec![Cell(93, 136)],
            ..Advice::default()
        };
        assert!(a.holds(Cell(87, 136)) && !a.holds(Cell(130, 100)));
    }

    fn scene() -> Value {
        json!({"frame":18_000,"tick":1125,"rally":[5,5],
            "units":[],"buildings":[
                {"id":"home","type":"NACNST","category":"building","x":5,"y":5,"health":100},
                {"id":"well","type":"CAOILD","category":"building","x":60,"y":60,"health":100},
                {"id":"old","type":"NAREFN","category":"building","x":5,"y":9,"health":100}
            ],
            "actions":[{"id":"buy","kind":"produce","category":"building","type":"NAREFN"}],
            "production":[],"terrain":[],"enemies":[],"neutralBuildings":[],
            "economy":{"credits":5000,"powerOutput":300,"powerDrain":10}})
    }

    fn turn<T>(
        v: &Value,
        registry: &mut crate::tracking::Registry,
        f: impl FnOnce(&Turn) -> T,
    ) -> T {
        use crate::{
            campaign::Opening,
            geography::Geography,
            options::{MatchMode, Policy},
            strategic::Intel,
            world::World,
        };
        let book = crate::rules::tests::compile(
            "[BuildingTypes]\n1=NACNST\n2=NAREFN\n3=CAOILD\n[NACNST]\nStrength=1000\nConstructionYard=yes\nFactory=BuildingType\n[NAREFN]\nStrength=1000\nCost=2000\nDockUnload=yes\nNumberOfDocks=1\n[CAOILD]\nCapturable=yes\nStrength=500\nProduceCashAmount=20\nProduceCashDelay=100\n\
             [VehicleTypes]\n1=CMIN\n2=HARV\n3=OTHER\n\
             [HARV]\nStrength=500\nSpeed=4\nHarvester=yes\nDock=NAREFN\n\
             [CMIN]\nStrength=500\nSpeed=4\nHarvester=yes\nTeleporter=yes\nDock=NAREFN\n\
             [OTHER]\nStrength=500\nSpeed=4\nHarvester=yes\nTeleporter=yes\nDock=GAREFN",
        );
        let w = World::read(v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        map.atlas.lodes = vec![(Cell(68, 60), 20_000), (Cell(114, 60), 20_000)];
        let ids = registry.advance(&w, &book);
        let policy = Policy {
            mode: MatchMode::NavalWar,
            ..Default::default()
        };
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive.opening = Opening::Island;
        let t = Turn {
            w: &w,
            book: &book,
            map: &map,
            ids: &ids,
            intel: &intel,
            policy,
        };
        f(&t)
    }

    fn step(
        colony: &mut Colony,
        p: &mut Production,
        v: &Value,
        submit: bool,
    ) -> (Advice, Vec<&'static str>) {
        turn(v, &mut Default::default(), |t| {
            let mut tasks = Activity::default();
            p.observe(t);
            colony.plan(t, p, &mut tasks, &mut vec![]);
            tasks.colony = colony.advise(t, |_| 0.);
            if submit {
                p.submitted(t, &["buy".into()]);
            }
            colony.submitted(t, p, &Investment::default(), &mut tasks);
            (tasks.colony, tasks.events)
        })
    }

    #[test]
    fn a_refinery_needs_room_by_its_field_when_the_index_is_available() {
        let wants = |v: &Value| {
            step(&mut Colony::default(), &mut Production::default(), v, false)
                .0
                .wants("NAREFN")
        };
        let mut v = scene();
        v["placeable"] = json!([{"type":"NAPOWR","keys":[]}]);
        assert!(wants(&v), "another type is not evidence");
        v["placeable"][0]["type"] = json!("NAREFN");
        assert!(!wants(&v), "nowhere to build");
        v["placeable"][0]["keys"] = json!([0, -1, 512 * 8 + 7]);
        assert!(!wants(&v), "a vacant site at home");
        v["placeable"][0]["keys"] = json!([512 * 60 + 64]);
        assert!(wants(&v), "beside the target field");
        v["placeable"][0]["keys"] = json!([]);
        v["actions"] = json!([{"id":"legal","kind":"place","type":"NAREFN","category":"building","x":64,"y":60}]);
        assert!(wants(&v), "the actual placement is legal");
    }

    #[test]
    fn an_unsubmitted_colony_does_not_reserve_a_refinery() {
        let mut colony = Colony::default();
        let mut p = Production::default();
        let (advice, _) = step(&mut colony, &mut p, &scene(), false);
        let mut m = Investment::default();
        assert_eq!(advice.request(&m), Some("NAREFN"));
        assert!(colony.project.is_none() && colony.retry.is_empty());
        m.selling = true;
        assert_eq!(advice.request(&m), None);
        m.selling = false;
        m.imminent = true;
        assert_eq!(advice.request(&m), None);
        assert!(
            advice.wants("NAREFN"),
            "the placement preference is independent"
        );
    }

    #[test]
    fn a_colony_requires_a_new_refinery_at_the_selected_field() {
        let well = Cell(60, 60);
        for (arrived, event, wait) in [
            (Some(Cell(64, 60)), "colony_settled", 0),
            (Some(Cell(11, 8)), "colony_misplaced", AHEAD as u32),
            (None, "colony_interrupted", 960),
        ] {
            let mut colony = Colony::default();
            let mut p = Production::default();
            let (advice, _) = step(&mut colony, &mut p, &scene(), true);
            assert!(advice.wants("NAREFN") && colony.project.is_some());
            let mut ready = scene();
            ready["frame"] = json!(18_016);
            ready["production"] =
                json!([{"category":"building","type":"NAREFN","progress":100,"state":"ready"}]);
            ready["actions"] = json!([{"id":"place","kind":"place","category":"building","type":"NAREFN","x":64,"y":60}]);
            let (advice, _) = step(&mut colony, &mut p, &ready, false);
            assert!(p.accepted_at("NAREFN", 18_000));
            assert!(advice.bias("NAREFN", Cell(64, 60)) < 0);
            assert_eq!(advice.bias("NAREFN", Cell(51, 60)), 0, "out of reach");
            let mut finish = scene();
            finish["frame"] = json!(18_032);
            if let Some(Cell(x, y)) = arrived {
                finish["buildings"].as_array_mut().unwrap().push(
                    json!({"id":"delivery","type":"NAREFN","category":"building","x":x,"y":y,"health":100}));
            }
            let (advice, events) = step(&mut colony, &mut p, &finish, false);
            assert!(events.contains(&event), "{event} {events:?}");
            assert!(colony.project.is_none() && !advice.wants("NAREFN"));
            if wait == 0 {
                assert!(advice.holds(Cell(64, 60)));
                assert!(colony.retry.is_empty());
                continue;
            }
            assert_eq!(colony.retry.get(&well), Some(&(18_032 + wait)));
            let mut other = finish.clone();
            other["frame"] = json!(18_048);
            other["buildings"].as_array_mut().unwrap().push(
                json!({"id":"second","type":"CAOILD","category":"building","x":105,"y":60,"health":100}));
            assert_eq!(
                step(&mut colony, &mut p, &other, false)
                    .0
                    .site
                    .unwrap()
                    .well,
                Cell(105, 60)
            );
            finish["frame"] = json!(18_032 + wait);
            assert_eq!(
                step(&mut colony, &mut p, &finish, false)
                    .0
                    .site
                    .unwrap()
                    .well,
                well
            );
        }
    }

    fn transfer_view(code: &str, water: bool) -> Value {
        let mut v = scene();
        v["maxOrdersPerStep"] = json!(1);
        v["buildings"].as_array_mut().unwrap().push(
            json!({"id":"far","type":"NAREFN","category":"building","x":64,"y":60,"health":100}),
        );
        v["units"] = json!([{"id":"miner","type":code,"category":"vehicle","health":100,
            "x":6,"y":5,"cargo":0,"capabilities":["enter"]}]);
        // One road from the worker to the unloading pad. A flooded segment
        // makes it two islands without changing the start or destination.
        let mut rows = vec![json!({"x":5,"y":5,"cells":"0".repeat(63)})];
        for y in 6..=61 {
            let tile = if water && y == 35 { "2" } else { "0" };
            rows.push(json!({"x":67,"y":y,"cells":tile}));
        }
        v["exploredTerrain"] = Value::Array(rows);
        v
    }

    fn transfer(
        colony: &mut Colony,
        registry: &mut crate::tracking::Registry,
        v: &Value,
        replacement: Option<&[String]>,
    ) -> (Vec<String>, Vec<&'static str>) {
        turn(v, registry, |t| {
            let mut tasks = Activity::default();
            let mut ledger = crate::execute::ledger::Ledger::default();
            let mut out = vec![];
            let p = Production::default();
            colony.plan(t, &p, &mut tasks, &mut out);
            ledger.note(&out, AUTHOR);
            let orders = crate::execute::resolve(t.w, out);
            let verdict = ledger.settle(t.w, replacement.unwrap_or(&orders));
            tasks.authors = ledger.authors(t, &verdict);
            colony.submitted(t, &p, &Investment::default(), &mut tasks);
            (orders, tasks.events)
        })
    }

    #[test]
    fn the_worker_must_reach_the_pad_and_be_allowed_to_unload_there() {
        let can = |code, water| {
            let v = transfer_view(code, water);
            !transfer(&mut Colony::default(), &mut Default::default(), &v, None)
                .0
                .is_empty()
        };
        assert!(can("CMIN", true));
        assert!(!can("HARV", true));
        assert!(can("HARV", false), "another field on this island");
        assert!(!can("OTHER", false), "another type of refinery");
    }

    #[test]
    fn a_declined_or_stale_entry_does_not_tie_up_the_worker_or_pad() {
        let mut colony = Colony::default();
        let mut registry = Default::default();
        let mut v = transfer_view("CMIN", true);
        let (old, events) = transfer(&mut colony, &mut registry, &v, Some(&[]));
        assert_eq!(old, ["r:1125:enter:miner:far"]);
        assert!(events.is_empty() && colony.jumps.is_empty() && colony.next == 0);
        v["tick"] = json!(1126);
        v["frame"] = json!(18_016);
        v["units"][0]["id"] = json!("new");
        v["buildings"][3]["id"] = json!("other");
        let (fresh, events) = transfer(&mut colony, &mut registry, &v, Some(&old));
        assert_eq!(fresh, ["r:1126:enter:new:other"]);
        assert!(events.is_empty() && colony.jumps.is_empty() && colony.next == 0);
        v["tick"] = json!(1127);
        v["frame"] = json!(18_032);
        let (_, events) = transfer(&mut colony, &mut registry, &v, None);
        assert_eq!(events, ["colony_jump"]);
        assert_eq!(colony.jumps.len(), 1);
        assert_eq!(colony.next, 18_272);
        // The alias is unchanged, but an untracked worker appeared far away.
        v["tick"] = json!(1128);
        v["frame"] = json!(18_048);
        v["units"][0]["x"] = json!(66);
        v["units"][0]["y"] = json!(61);
        let (next, events) = transfer(&mut colony, &mut registry, &v, None);
        assert!(events.is_empty() && next.is_empty() && colony.jumps.is_empty());
        assert_eq!(colony.failures, 0);
    }

    #[test]
    fn an_arrival_needs_a_new_observation_and_loss_of_the_pad_releases_the_worker() {
        for lost in [false, true] {
            let mut colony = Colony::default();
            let mut registry = Default::default();
            let mut v = transfer_view("CMIN", true);
            v["units"][0]["x"] = json!(43);
            v["units"][0]["y"] = json!(60);
            assert_eq!(
                transfer(&mut colony, &mut registry, &v, None).1,
                ["colony_jump"]
            );
            v["frame"] = json!(18_016);
            v["tick"] = json!(1126);
            v["units"][0]["x"] = json!(44);
            if lost {
                v["buildings"].as_array_mut().unwrap().pop();
            }
            let (_, events) = transfer(&mut colony, &mut registry, &v, None);
            assert_eq!(events.contains(&"colony_arrived"), !lost);
            assert!(colony.jumps.is_empty());
            assert_eq!(colony.failures, 0);
        }
    }
}
