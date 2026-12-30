//! Oil derricks split the map into zones that lie apart from the base. This
//! module keeps a record of each zone that is held, prices it, and decides
//! whether a gun next to it saves more than it costs. A derrick that falls
//! takes the houses around it along, so the same record also prices every
//! building site within its blast.
use crate::{
    ballistics::{edge, middle},
    combat::Turn,
    outpost::fortify::ground_gun,
    rules::{Kind, Stats},
    strategic::{point, price},
    world::{Cell, text},
};
use buro_strategy::zone::{Assets, Record, doom, loss, relief, worth};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Cells between two wells of the same zone.
const JOIN: i32 = 10;
/// Cells around a well in which an enemy counts as a visitor.
const SCOPE: i32 = 10;
/// Frames without an enemy that end a visit.
const LULL: u32 = 1_500;
/// Frame around which most games are decided, and the shortest and longest
/// time ahead that a purchase is judged by.
const END: u32 = 28_000;
const AHEAD: (u32, u32) = (6_000, 15_000);
/// Credits saved for each credit spent. Money that waits for a raid does not
/// work elsewhere.
const YIELD: f64 = 1.3;
/// Cells that the gun stands in front of the wells.
const FRONT: i32 = 3;
/// Cells around home that its own guns and tanks cover.
const HOME: i32 = 14;
/// Percent of a house in a zone that a raid costs besides the blast.
const RAZE: i32 = 30;
/// Placement score of the chosen spot. It has to outweigh the pull of the
/// home front, which is limited to 3,200.
const PULL: i32 = 7_000;

/// Credits that a second naval yard saves for each cell that it lies closer to
/// the enemy: about four ships of 1,200 credits still come out of it, each
/// needs twenty-five frames for a cell and serves for some 6,000 frames.
const LEAD: i32 = 4 * 1_200 * 25 / 6_000;
/// Cells beyond which a shorter way counts no more. A yard at the gate of the
/// enemy is a gift.
const CLOSER: i32 = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Zone {
    wells: BTreeSet<Cell>,
    /// The place stays known after the last well is gone.
    center: Cell,
    seen: Option<u32>,
    record: Record,
}

#[derive(Default)]
pub struct Zones {
    list: Vec<Zone>,
    frame: Option<u32>,
}

fn mean(wells: &BTreeSet<Cell>) -> Option<Cell> {
    let n = i32::try_from(wells.len()).ok().filter(|&n| n > 0)?;
    let sum = wells.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
    Some(Cell(sum.0 / n, sum.1 / n))
}

fn near(p: Cell, q: Cell, r: i32) -> bool {
    p.d(q) <= r * r
}

impl Zones {
    /// Follows the wells that are held and the enemies around them. Returns
    /// how many wells were lost.
    fn track(&mut self, wells: &BTreeSet<Cell>, foes: &[Cell], now: u32) -> usize {
        let step = self.frame.map_or(0, |f| now.saturating_sub(f));
        self.frame = Some(now);
        let mut gone = 0;
        for z in &mut self.list {
            if !z.wells.is_empty() {
                z.record.held = z.record.held.saturating_add(step);
            }
            let lost: Vec<Cell> = z.wells.difference(wells).copied().collect();
            for p in &lost {
                z.wells.remove(p);
            }
            gone += lost.len();
            z.record.losses += lost.len() as u32;
        }
        for &p in wells {
            if self.list.iter().any(|z| z.wells.contains(&p)) {
                continue;
            }
            let home = self
                .list
                .iter_mut()
                .find(|z| near(z.center, p, JOIN) || z.wells.iter().any(|&q| near(p, q, JOIN)));
            if let Some(z) = home {
                z.wells.insert(p);
            } else {
                self.list.push(Zone {
                    wells: BTreeSet::from([p]),
                    center: p,
                    seen: None,
                    record: Record::default(),
                });
            }
        }
        for z in &mut self.list {
            z.center = mean(&z.wells).unwrap_or(z.center);
            let visited = z
                .wells
                .iter()
                .any(|&w| foes.iter().any(|&f| near(w, f, SCOPE)));
            if visited {
                if z.seen.is_none_or(|f| now.saturating_sub(f) > LULL) {
                    z.record.visits += 1;
                }
                z.seen = Some(now);
            }
        }
        gone
    }

    pub fn plan(&mut self, t: &Turn, events: &mut Vec<&'static str>) -> Advice {
        let wells: BTreeSet<Cell> =
            t.w.bases
                .iter()
                .filter(|b| t.book.kind(b.code) == Kind::Oil)
                .map(|b| b.pos)
                .collect();
        let foes: Vec<Cell> = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy
                    && e.danger > 0
                    && !e.miner
                    && !e.stats.building
                    && !e.stats.air
                    && !e.stats.naval
            })
            .map(|e| e.center())
            .collect();
        if self.track(&wells, &foes, t.w.frame) > 0 {
            events.push("zone_well_lost");
        }
        let Some(well) = t.w.bases.iter().find(|b| t.book.kind(b.code) == Kind::Oil) else {
            return Advice::default();
        };
        let well = t.book.profile(*well);
        let ahead = horizon(t.w.frame);
        let gun = gun(t).filter(|_| t.policy.knobs.on("zone-guard"));
        let mut advice = Advice {
            well: Some(well),
            ..Advice::default()
        };
        let mut best = 0.0;
        for z in self.list.iter().filter(|z| !z.wells.is_empty()) {
            let assets = assets(t, z, well);
            let saved = relief(assets, z.record, ahead);
            let risk = doom(z.record, assets.guns, ahead);
            advice.risks.extend(z.wells.iter().map(|&p| (p, risk)));
            if let Some((code, cost)) = &gun
                && saved - f64::from(*cost) * YIELD > best
            {
                best = saved - f64::from(*cost) * YIELD;
                advice.need = Some(code.clone());
                advice.spot = Some((z.wells.clone(), front(z.center, foe_side(t))));
            }
            advice.report.push(json!({
                "at":[z.center.0,z.center.1],"wells":z.wells.len(),"held":z.record.held,
                "visits":z.record.visits,"losses":z.record.losses,"guns":assets.guns,
                "worth":worth(assets, ahead) as i64,"burns":assets.burns,
                "risk":(risk * 100.0) as i64,"loss":loss(assets, z.record, ahead) as i64,
                "gun":saved as i64
            }));
        }
        advice
    }
}

fn horizon(now: u32) -> u32 {
    END.saturating_sub(now).clamp(AHEAD.0, AHEAD.1)
}

fn foe_side(t: &Turn) -> Cell {
    t.map.atlas.opposite.unwrap_or(t.w.rally)
}

/// The place between the wells and the enemy.
fn front(center: Cell, foe: Cell) -> Cell {
    let way = center.d(foe).isqrt().max(1);
    let at = |a: i32, b: i32| a + (b - a) * FRONT / way;
    Cell(at(center.0, foe.0), at(center.1, foe.1))
}

/// The cheapest gun against ground forces that can be bought and powered now.
fn gun(t: &Turn) -> Option<(String, i32)> {
    t.w.offers
        .iter()
        .filter(|o| matches!(text(o, "kind"), "produce" | "place"))
        .map(|o| text(o, "type"))
        .filter(|code| ground_gun(t, code))
        .filter_map(|code| {
            let s = t.book.get(code, "building", 0, None);
            let powered = s.power >= 0 || t.w.surplus.is_some_and(|x| x + s.power >= 0);
            powered.then(|| (code.to_owned(), s.price))
        })
        .min_by_key(|x| (x.1, x.0.clone()))
}

/// Credits that a house of this price loses to a blast. A house that stands
/// is repaired at a fraction of its price.
fn burnt(price: i32, full: i32, damage: i32) -> i32 {
    if damage <= 0 || price <= 0 {
        0
    } else if damage >= full {
        price
    } else {
        (i64::from(price) * i64::from(damage) / i64::from(full.max(1)) / 5) as i32
    }
}

fn blast(t: &Turn, well: Stats, at: Cell, code: &str, site: Cell) -> i32 {
    let s = t.book.get(code, "building", 0, None);
    let core = middle(at, well.footprint);
    let way = point(edge(site, s.footprint, core)).distance(point(core));
    burnt(price(s), s.full, well.blast(&s).at(way))
}

fn assets(t: &Turn, z: &Zone, well: Stats) -> Assets {
    let mut a = Assets::default();
    if well.frequency > 0 {
        a.income = z.wells.len() as i32 * well.income * 10_000 / well.frequency;
    }
    for b in &t.w.bases {
        if t.book.kind(b.code) == Kind::Oil {
            continue;
        }
        let hit = z.wells.iter().map(|&p| blast(t, well, p, b.code, b.pos));
        a.burns = a.burns.saturating_add(hit.max().unwrap_or(0));
        if ground_gun(t, b.code) && b.hp != Some(0) {
            let reach = crate::valuation::range_cells(t.book.profile(*b), false);
            a.guns += usize::from(z.wells.iter().any(|&p| near(p, b.pos, reach)));
        }
    }
    a
}

/// What the record of all zones says to the builders.
#[derive(Clone, Default)]
pub struct Advice {
    /// A gun that pays for itself next to `spot`.
    pub need: Option<String>,
    spot: Option<(BTreeSet<Cell>, Cell)>,
    /// Every well that is held, and the chance that it falls.
    risks: Vec<(Cell, f64)>,
    well: Option<Stats>,
    report: Vec<Value>,
}

impl Advice {
    pub fn diagnostic(&self) -> Value {
        json!({"zones":self.report,"need":self.need})
    }

    /// The chance that this well falls while a purchase still has to pay.
    pub fn risk(&self, well: Cell) -> f64 {
        let known = self.risks.iter().find(|x| x.0 == well);
        known.map_or(0.0, |x| x.1)
    }

    /// Placement score, lower is better: the credits that a raid on the zone
    /// is likely to cost at this place, and the pull of the zone that waits for
    /// a gun. A refinery next to far ore has to be worth more than its risk.
    pub fn bias(&self, t: &Turn, code: &str, at: Cell) -> i32 {
        let Some(well) = self.well else {
            return 0;
        };
        let mut score = 0;
        if t.policy.knobs.on("zone-risk") {
            let cost = price(t.book.get(code, "building", 0, None));
            let burns = |p: Cell| blast(t, well, p, code, at);
            score += self
                .risks
                .iter()
                .map(|&(p, risk)| {
                    let razed = exposed(cost, at, p, t.w.home);
                    f64::from(burns(p).max(razed)) * risk
                })
                .fold(0.0, f64::max) as i32;
        }
        if self.need.as_deref() == Some(code)
            && let Some((wells, front)) = &self.spot
        {
            let s = t.book.get(code, "building", 0, None);
            let reach = crate::valuation::range_cells(s, false);
            score += pull(wells, *front, at, reach);
        }
        let docks = crate::knowledge::PORT_CODES;
        if t.policy.knobs.on("zone-yard")
            && docks.contains(&code)
            && t.w.count(docks) > 0
            && self.risks.iter().any(|x| near(at, x.0, SCOPE))
        {
            score -= lead(t.w.home, at, foe_side(t));
        }
        score
    }
}

/// What a second naval yard beside a derrick saves because its ships reach the
/// enemy sooner. The risk of the zone is charged separately, so the yard only
/// goes there while the zone is quiet enough.
fn lead(home: Cell, at: Cell, foe: Cell) -> i32 {
    let closer = home.d(foe).isqrt() - at.d(foe).isqrt();
    closer.clamp(0, CLOSER) * LEAD
}

/// Credits that a raid on the well costs at a house out of reach of the base.
fn exposed(cost: i32, at: Cell, well: Cell, home: Cell) -> i32 {
    if near(at, well, SCOPE) && !near(at, home, HOME) {
        cost * RAZE / 100
    } else {
        0
    }
}

/// How well a gun at this place covers the wells and faces the enemy.
fn pull(wells: &BTreeSet<Cell>, front: Cell, at: Cell, reach: i32) -> i32 {
    let covered = wells.iter().filter(|&&p| near(p, at, reach)).count() as i32;
    if covered == 0 {
        return 0;
    }
    let way = front.d(at).isqrt().min(20);
    -(PULL * covered / wells.len().max(1) as i32) + way * 90
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Cell = Cell(68, 55);
    const B: Cell = Cell(72, 58);
    const FAR: Cell = Cell(120, 90);

    fn set(p: &[Cell]) -> BTreeSet<Cell> {
        p.iter().copied().collect()
    }

    #[test]
    fn wells_close_together_form_one_zone() {
        let mut z = Zones::default();
        assert_eq!(z.track(&set(&[A, B, FAR]), &[], 1_000), 0);
        assert_eq!(z.list.len(), 2);
        assert_eq!(z.list[0].wells.len(), 2);
        assert_eq!(z.list[0].center, Cell(70, 56));
        z.track(&set(&[A, B, FAR]), &[], 1_016);
        assert_eq!(z.list[0].record.held, 16);
    }

    #[test]
    fn one_raid_is_one_visit_however_long_it_stays() {
        let mut z = Zones::default();
        let (wells, foe) = (set(&[A]), [Cell(A.0 + 5, A.1)]);
        z.track(&wells, &foe, 1_000);
        z.track(&wells, &foe, 1_016);
        z.track(&wells, &[], 2_000);
        z.track(&wells, &foe, 2_400);
        assert_eq!(z.list[0].record.visits, 1, "the same raid");
        z.track(&wells, &foe, 2_400 + LULL + 1);
        assert_eq!(z.list[0].record.visits, 2);
        // Somebody who passes at a distance is no visitor.
        let mut z = Zones::default();
        z.track(&wells, &[Cell(A.0 + SCOPE + 1, A.1)], 1_000);
        assert_eq!(z.list[0].record.visits, 0);
    }

    #[test]
    fn a_lost_well_is_remembered_and_can_come_back() {
        let mut z = Zones::default();
        z.track(&set(&[A, FAR]), &[A], 1_000);
        assert_eq!(z.track(&set(&[FAR]), &[], 1_016), 1);
        let held = z.list[0].record.held;
        z.track(&set(&[FAR]), &[], 5_000);
        assert_eq!(z.list[0].record.held, held, "nothing is held there");
        assert_eq!(z.track(&set(&[A, FAR]), &[], 5_016), 0);
        assert_eq!(z.list.len(), 2, "the old record goes on");
        assert_eq!((z.list[0].record.visits, z.list[0].record.losses), (1, 1));
    }

    #[test]
    fn a_gun_goes_between_the_wells_and_the_enemy() {
        let f = front(A, Cell(68, 95));
        assert_eq!(f, Cell(68, 55 + FRONT));
        assert_eq!(front(A, A), A);
        let wells = set(&[A, B]);
        let good = pull(&wells, f, Cell(70, 58), 5);
        assert!(good < pull(&wells, f, Cell(70, 52), 5), "the far side");
        assert!(good < pull(&wells, f, Cell(66, 56), 5), "one well only");
        assert!(good < -3_200, "stronger than the pull of the home front");
        assert_eq!(pull(&wells, f, FAR, 5), 0);
    }

    #[test]
    fn an_installed_gun_and_a_candidate_cover_the_same_six_cell_ring() {
        use crate::{
            geography::Geography, options::Policy, rules::tests::compile, strategic::Intel,
            tracking::Registry, world::World,
        };
        let book = compile(
            "[BuildingTypes]\n9=TOWER\n10=PUMP\n[TOWER]\nCost=500\nStrength=400\nPrimary=Gun\n[PUMP]\nCapturable=yes\nProduceCashAmount=20\nProduceCashDelay=100\n",
        );
        let v = json!({"tick":100,"frame":1600,"rally":[10,10],"units":[],
            "buildings":[{"id":"well","type":"PUMP","category":"building","x":68,"y":55},
              {"id":"gun","type":"TOWER","category":"building","x":74,"y":55,"health":100},
              {"id":"far","type":"TOWER","category":"building","x":68,"y":62,"health":100}],
            "production":[], "actions":[], "enemies":[], "terrain":[], "neutralBuildings":[],
            "economy":{"credits":1400,"powerOutput":400,"powerDrain":100}});
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &book);
        let policy = Policy::default();
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            book: &book,
            ids: &ids,
            policy,
            intel: &intel,
            map: &Geography::default(),
        };
        let mut zones = Zones::default();
        let mut advice = zones.plan(&t, &mut Vec::new());
        assert_eq!(advice.report[0]["guns"], 1);
        advice.need = Some("TOWER".to_owned());
        advice.spot = Some((set(&[A]), front(A, FAR)));
        // Isolate reach from the separate expected blast penalty.
        advice.risks.clear();
        assert!(advice.bias(&t, "TOWER", Cell(74, 55)) < -3200);
        assert_eq!(advice.bias(&t, "TOWER", Cell(68, 62)), 0);
    }

    #[test]
    fn a_blast_takes_weak_houses_and_scratches_strong_ones() {
        assert_eq!(burnt(500, 400, 660), 500);
        assert_eq!(burnt(2_000, 1_000, 500), 200);
        assert_eq!(burnt(2_000, 1_000, 0), 0);
        assert_eq!(burnt(0, 0, 100), 0);
        assert_eq!(edge(Cell(10, 10), (4, 3), Cell(20, 11)), Cell(13, 11));
        assert_eq!(edge(Cell(10, 10), (4, 3), Cell(11, 11)), Cell(11, 11));
    }

    #[test]
    fn a_second_yard_goes_to_a_quiet_zone_on_the_way_to_the_enemy() {
        let (home, foe) = (Cell(20, 50), Cell(100, 50));
        let ahead = lead(home, Cell(50, 50), foe);
        assert_eq!(ahead, 30 * LEAD);
        assert_eq!(lead(home, Cell(5, 50), foe), 0, "the wrong way");
        assert_eq!(lead(home, Cell(95, 50), foe), CLOSER * LEAD);
        // The fate of a yard of 1,000 credits at a derrick far from home.
        let razed = f64::from(exposed(1_000, Cell(50, 50), Cell(52, 50), home));
        let quiet = Record {
            held: 10_000,
            ..Record::default()
        };
        let raided = Record {
            held: 2_000,
            visits: 6,
            losses: 4,
        };
        let price = |r| razed * doom(r, 0, AHEAD.1);
        assert!(price(quiet) < f64::from(ahead) / 4.0);
        // Three cells of way are not worth it where the wells keep falling.
        assert!(price(raided) > f64::from(lead(home, Cell(23, 50), foe)));
    }

    #[test]
    fn a_house_far_from_home_shares_the_fate_of_the_zone() {
        let home = Cell(40, 40);
        assert_eq!(exposed(2_000, Cell(70, 56), A, home), 600);
        assert_eq!(exposed(2_000, Cell(70, 80), A, home), 0, "another place");
        let well = Cell(46, 44);
        assert_eq!(exposed(2_000, Cell(48, 44), well, home), 0, "covered");
    }

    #[test]
    fn late_purchases_are_judged_by_less_time() {
        assert_eq!(horizon(2_000), AHEAD.1);
        assert_eq!(horizon(20_000), 8_000);
        assert_eq!(horizon(90_000), AHEAD.0);
    }
}
