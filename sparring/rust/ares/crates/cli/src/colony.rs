//! A captured derrick on a free island carries houses, and that island has as
//! much ore as the home one. The ore at home ends at twenty-five thousand
//! frames, and until now five workers stood idle from then on while the other
//! field was never touched. This module prices a refinery beside such a derrick
//! and sends the idle workers over: a chrono miner needs no boat to dock.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Kind, Role},
    world::{Cell, Object, list, num, text},
};
use ares_tasks::Actor;
use serde_json::{Value, json};
use std::collections::BTreeMap;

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

#[derive(Clone, Default)]
pub struct Advice {
    /// The house that pays for itself beside `well`.
    pub need: Option<String>,
    site: Option<(Cell, Cell)>,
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
            (Some(need), Some((well, field))) if need == code && near(at, well, 10) => {
                pull(at, field)
            }
            _ => 0,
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

#[derive(Default)]
pub struct Colony {
    /// Workers on their way, with the frame of the order.
    jumps: BTreeMap<Actor, u32>,
    failures: usize,
    next: u32,
    site: Option<(Cell, Cell)>,
}

/// All ore that is known, read once for all fields.
fn survey(t: &Turn) -> Vec<(Cell, i64)> {
    if t.policy.knobs.on("ore-memory") {
        return t.map.ore.iter().map(|(&p, &n)| (p, n)).collect();
    }
    list(t.w.view, "terrain")
        .iter()
        .filter(|c| c["kind"] == 5)
        .filter_map(|c| Some((Cell::at(c)?, c["ore"].as_i64()?)))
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
    pub fn advise(&mut self, t: &Turn, risk: impl Fn(Cell) -> f64) -> Advice {
        let mut advice = Advice::default();
        if !t.policy.knobs.on("ore-colony") || !crate::economy::harbour::active(t) {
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
        let Some((code, price)) = t.book.codes_of_kind(Kind::Refinery).iter().find_map(|c| {
            let known = t.w.offers.iter().any(|o| {
                matches!(text(o, "kind"), "produce" | "place") && text(o, "type") == c.as_str()
            });
            known.then(|| (c.clone(), t.book.get(c, "building", 0, None).price))
        }) else {
            return advice;
        };
        let underway = list(t.w.view, "production")
            .iter()
            .any(|q| text(q, "type") == code.as_str());
        let best = (t.w.bases.iter())
            .filter(|b| t.book.kind(b.code) == Kind::Oil && !near(b.pos, t.w.home, HOME))
            .flat_map(|b| fields.iter().map(move |f| (b.pos, *f)))
            .filter(|(well, f)| near(*well, f.0, LAND) && !works(f.0))
            .map(|(well, f)| (gain(workers, home, f.1, risk(well)), well, f))
            .max_by_key(|x| (x.0, std::cmp::Reverse(x.1.d(x.2.0)), x.1));
        advice.report = json!({"home":home,"workers":workers,"held":advice.held.len(),
            "fields":fields.iter().map(|f|json!([f.0.0,f.0.1,f.1])).collect::<Vec<_>>(),
            "best":best.map(|x|json!([x.0,x.1.0,x.1.1,x.2.0.0,x.2.0.1])),"failures":self.failures});
        // The price of a house that is paid for no longer counts.
        let pays = |x: &(i64, Cell, (Cell, i64))| {
            x.0 * 100 >= i64::from(price.max(1)) * RETURN
                || underway && x.2.1 >= DREGS && self.site == Some((x.1, x.2.0))
        };
        self.site = best.filter(pays).map(|(_, well, f)| (well, f.0));
        advice.site = self.site;
        advice.need = self.site.map(|_| code);
        advice
    }

    /// Sends the workers over, one after the other.
    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("ore-colony") || !crate::economy::harbour::active(t) {
            *self = Self::default();
            return;
        }
        let now = t.w.frame;
        // Nothing to do before a refinery stands over there.
        if refineries(t).all(|b| near(b.pos, t.w.home, HOME)) {
            self.jumps.clear();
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
            self.jumps.clear();
            return;
        };
        let workers: Vec<(Actor, Object<'a>)> = (t.ids.units.iter())
            .filter(|(_, u)| t.book.has_role(u.code, Role::Miner))
            .map(|(&id, &u)| (id, u))
            .collect();
        let over = |u: &Object| near(u.pos, dock.pos, DOCK + 4) || near(u.pos, field, DOCK);
        for (id, u) in &workers {
            let Some(&since) = self.jumps.get(id) else {
                continue;
            };
            if over(u) {
                self.jumps.remove(id);
                tasks.events.push("colony_arrived");
            } else if now.saturating_sub(since) >= JUMP.0 {
                self.jumps.remove(id);
                self.failures += 1;
                tasks.events.push("colony_failed");
            } else {
                tasks.occupied.insert(*id);
            }
        }
        self.jumps
            .retain(|id, _| workers.iter().any(|w| w.0 == *id));
        let danger =
            t.intel.targets.iter().any(|e| {
                e.enemy && e.danger > 0 && !e.miner && near(e.center(), dock.pos, FIELD + 3)
            });
        if now < self.next || self.failures >= JUMP.1 || danger {
            return;
        }
        let there = workers.iter().filter(|x| over(&x.1)).count() + self.jumps.len();
        let home = home_ore(t, &lots);
        if there >= share(workers.len(), home, left) {
            return;
        }
        let next = workers
            .iter()
            .filter(|(id, u)| !over(u) && !self.jumps.contains_key(id))
            .filter(|(id, u)| !tasks.occupied.contains(id) && u.can("enter"))
            // A loaded one unloads over there as well as at home.
            .min_by_key(|(id, u)| (num(u.raw, "cargo") != Some(0), *id));
        if let Some(&(id, u)) = next {
            out.push((196, Intent::Interact(u, "enter", dock)));
            tasks.occupied.insert(id);
            tasks.events.push("colony_jump");
            self.jumps.insert(id, now);
            // The pad takes one after the other.
            self.next = now + 240;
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
            site: Some((well, field)),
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
}
