//! Desolators against a crowd. A deployed one floods ten cells with radiation
//! that kills a basic soldier near its center in half a second. The crowd
//! shoots four cells far, so it walks through the field before its first shot,
//! provided the desolator deploys in time and nobody of the own army stands
//! inside. Crews of bunkers are safe, everybody else keeps out.
use super::*;
use crate::rules::Stats;

/// Above every other order for these units but below repairs in progress.
const PRIORITY: u8 = 216;
/// A crowd this far away reaches the field during the deployment.
const ALARM: i32 = 13;
const CROWD: usize = 4;
/// The same order switches both ways, so a second one during the animation
/// would cancel the first.
const SWITCH: u32 = 96;
/// Smaller groups are not worth a walk across the map.
const HERD: i32 = 8;
/// Older sightings no longer tell where a group stands.
const FRESH: u32 = 1_800;
/// Longest walk toward a herd that nobody sees any more.
const PURSUIT: u32 = 2_400;
/// Tanks this close to home still belong to its defence.
const CAMP: i32 = 18;
/// Fewer tanks are no column.
const COLUMN: usize = 3;
/// Places of the desolators ahead of the foremost gun.
const AHEAD: i32 = 2;

pub(super) fn erupts(s: &Stats) -> bool {
    s.deployer && s.deploy_fire && s.deployed.radiates() && s.deployed.radius > 0
}

/// Radius of the field in cells.
pub(super) fn field(s: &Stats) -> i32 {
    s.deployed.radius / 256
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Deploy,
    Hold,
    Rise,
    Free,
}

/// `gain` and `loss` are the exposed credits of both sides.
fn step(deployed: bool, crowd: usize, nearest: Option<i32>, gain: i64, loss: i64) -> Step {
    let close = nearest.is_some_and(|d| d <= ALARM);
    match (deployed, close) {
        (false, true) if crowd >= CROWD && gain >= loss * 2 => Step::Deploy,
        (true, true) => Step::Hold,
        // A straggler farther off still sees the field, so wait for him.
        (true, false) if nearest.is_some_and(|d| d <= ALARM + 4) => Step::Hold,
        (true, false) => Step::Rise,
        _ => Step::Free,
    }
}

/// Where the rival's soldiers gather: the densest remembered group that no gun
/// covers. `seen` holds the place and the age of every contact.
fn quarry(seen: &[(Cell, u32)], guns: &[Cell], from: Cell) -> Option<Cell> {
    seen.iter()
        .filter(|(p, _)| guns.iter().all(|g| g.d(*p) > 7 * 7))
        .map(|&(p, age)| {
            let n = seen.iter().filter(|(q, _)| q.d(p) <= 7 * 7).count() as i32;
            (n, age, p)
        })
        .filter(|x| x.0 >= HERD)
        .max_by_key(|&(n, age, p)| (n * 8 - age as i32 / 128 - p.d(from).isqrt() / 4, p))
        .map(|x| x.2)
}

/// The place of a tank column that left the base: the member with the most
/// others around it. Tanks hardly notice the field that clears their way.
fn column(tanks: &[Cell], home: Cell) -> Option<Cell> {
    let out = tanks
        .iter()
        .filter(|p| p.d(home) > CAMP * CAMP)
        .collect::<Vec<_>>();
    out.iter()
        .map(|p| (out.iter().filter(|q| q.d(**p) <= 8 * 8).count(), **p))
        .filter(|x| x.0 >= COLUMN)
        .max_by_key(|&(n, p)| (n, p))
        .map(|x| x.1)
}

/// Own desolators that are fit for the crowd.
/// Remembered rival soldiers that can flood a field.
pub(crate) fn threats(t: &Turn) -> Vec<Cell> {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| c.category == "infantry" && erupts(&t.book.get(&c.code, "infantry", 0, None)))
        .map(|c| c.cell)
        .collect()
}

/// Whether basic soldiers stay at home because of them. One field empties a
/// whole column, and the square law knows nothing about it.
pub(crate) fn deterred(t: &Turn, code: &str) -> bool {
    t.policy.knobs.on("field-caution")
        && crate::knowledge::BASIC_INFANTRY_CODES.contains(&code)
        && !threats(t).is_empty()
}

pub(crate) fn carriers(t: &Turn) -> Vec<Cell> {
    if !t.policy.knobs.on("eruption") {
        return Vec::new();
    }
    t.w.units
        .iter()
        .filter(|u| u.category == "infantry" && erupts(&t.book.profile(**u)))
        .map(|u| u.pos)
        .collect()
}

/// Places for soldiers who must stay out of the field: at the yard's far side.
pub(super) fn shelter(t: &Turn, front: &[Cell], toward: Cell, n: usize) -> Vec<Cell> {
    let home = t.w.home;
    let mut out = Vec::new();
    for x in -14..=14 {
        for y in -14..=14 {
            let p = Cell(home.0 + x, home.1 + y);
            if front.iter().all(|f| f.d(p) > 11 * 11)
                && t.map.atlas.inside(p)
                && t.map.walk(p)
                && !t.map.obstruction(p)
            {
                out.push((p.d(home) - p.d(toward) / 8, p));
            }
        }
    }
    out.sort_unstable();
    out.into_iter().map(|x| x.1).take(n.max(1)).collect()
}

impl Commander {
    pub fn eruption<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("eruption") {
            return;
        }
        let units = t
            .ids
            .units
            .iter()
            .filter(|(_, u)| u.category == "infantry")
            .map(|(&id, &u)| (id, u, t.book.profile(u)))
            .filter(|(_, _, s)| erupts(s))
            .collect::<Vec<_>>();
        if units.is_empty() {
            return;
        }
        let soldiers = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy && e.object.category == "infantry" && !e.stats.air && !e.stats.rad_immune()
            })
            .collect::<Vec<_>>();
        let value = |s: &Stats, hp: i32| i64::from(s.price.max(0)) * i64::from(hp) / 100;
        let guns =
            t.w.bases
                .iter()
                .filter(|b| b.pos.d(t.w.home) <= 24 * 24)
                .filter(|b| crate::shelters::armed(t, **b).is_some())
                .map(|b| b.pos)
                .collect::<Vec<_>>();
        // One line holds at home, the other goes for the rival's herd.
        let siege = soldiers
            .iter()
            .filter(|e| e.center().d(t.w.home) <= 36 * 36)
            .count()
            >= CROWD;
        let contacts = &t.intel.knowledge.contacts;
        let herd = contacts
            .iter()
            .filter(|c| c.category == "infantry")
            .map(|c| (c, t.w.frame.saturating_sub(c.seen)))
            .filter(|(c, age)| {
                *age <= FRESH && !t.book.get(&c.code, "infantry", 0, None).rad_immune()
            })
            .map(|(c, age)| (c.cell, age))
            .collect::<Vec<_>>();
        let nests = contacts
            .iter()
            .filter(|c| c.fixed && t.book.get(&c.code, &c.category, 0, None).primary.base > 0)
            .map(|c| c.cell)
            .collect::<Vec<_>>();
        let quarry = (t.policy.knobs.on("rad-hunt") && !siege && units.len() >= 2)
            .then(|| quarry(&herd, &nests, t.w.home))
            .flatten();
        // The walk outlasts the last sighting. A hunter turns around only
        // after he has seen the place empty.
        let arrived = |p: Cell| units.iter().any(|(_, u, _)| u.pos.d(p) <= 6 * 6);
        if let Some(p) = quarry {
            self.prey = Some((p, t.w.frame));
        } else if siege
            || units.len() < 2
            || self
                .prey
                .is_some_and(|(p, f)| arrived(p) || t.w.frame.saturating_sub(f) > PURSUIT)
        {
            self.prey = None;
        }
        let quarry = self.prey.map(|x| x.0);
        let tanks =
            t.w.units
                .iter()
                .filter(|u| u.category == "vehicle")
                .filter(|u| {
                    let s = t.book.profile(**u);
                    s.primary.base > 0 && !s.air && u.hp.unwrap_or(100) >= 40
                })
                .map(|u| u.pos)
                .collect::<Vec<_>>();
        let column = (t.policy.knobs.on("rad-escort") && !siege)
            .then(|| column(&tanks, t.w.home))
            .flatten();
        for (i, (id, u, s)) in units.into_iter().enumerate() {
            let r = field(&s);
            let near = soldiers
                .iter()
                .map(|e| (e.center().d(u.pos), e))
                .filter(|(d, _)| *d <= (ALARM + 4).pow(2))
                .collect::<Vec<_>>();
            let nearest = near.iter().map(|x| x.0.isqrt()).min();
            let crowd = near.iter().filter(|x| x.0 <= ALARM * ALARM).count();
            let gain = near
                .iter()
                .filter(|x| x.0 <= ALARM * ALARM)
                .map(|(_, e)| value(&e.stats, e.object.hp.unwrap_or(100)))
                .sum::<i64>();
            let loss =
                t.w.units
                    .iter()
                    .filter(|o| o.id != u.id && o.category == "infantry" && o.pos.d(u.pos) < r * r)
                    .map(|o| (o, t.book.profile(*o)))
                    .filter(|(_, p)| !p.rad_immune())
                    .map(|(o, p)| value(&p, o.hp.unwrap_or(100)))
                    .sum::<i64>();
            let deployed = u.raw["deployed"] == true;
            let toggle = || t.w.actions(u).find(|x| x["kind"] == "deploy");
            let recent = self
                .toggled
                .get(&id)
                .is_some_and(|f| t.w.frame.saturating_sub(*f) < SWITCH);
            if recent {
                a.occupied.insert(id);
                continue;
            }
            match step(deployed, crowd, nearest, gain, loss) {
                Step::Deploy => {
                    a.occupied.insert(id);
                    if let Some(x) = toggle() {
                        out.push((PRIORITY, Intent::Offered(x)));
                        self.toggled.insert(id, t.w.frame);
                        a.events.push("eruption");
                    }
                }
                Step::Hold => {
                    a.occupied.insert(id);
                }
                Step::Rise => {
                    a.occupied.insert(id);
                    if let Some(x) = toggle() {
                        out.push((PRIORITY, Intent::Offered(x)));
                        self.toggled.insert(id, t.w.frame);
                        a.events.push("eruption_over");
                    }
                }
                Step::Free => {
                    // A few soldiers are dealt with by the beam.
                    let reach = s.primary.range / SCALE + 1;
                    if let Some((_, e)) = near
                        .iter()
                        .filter(|x| x.0 <= reach * reach)
                        .min_by_key(|x| x.0)
                    {
                        a.occupied.insert(id);
                        if text(u.raw, "target").is_empty() {
                            out.push((PRIORITY, Intent::Route(u, e.center(), true)));
                        }
                        continue;
                    }
                    if let Some(p) = column.filter(|_| i > 0) {
                        a.occupied.insert(id);
                        if u.pos.d(p) > 3 * 3 {
                            out.push((PRIORITY, Intent::Route(u, p, false)));
                        }
                        a.events.push("rad_escort");
                        continue;
                    }
                    if let Some(p) = quarry.filter(|_| i > 0 && u.hp.unwrap_or(100) >= 60) {
                        a.occupied.insert(id);
                        out.push((PRIORITY, Intent::Route(u, p, false)));
                        a.events.push("rad_hunt");
                        continue;
                    }
                    let Some(def) = t.intel.directive.operation.rush_defense else {
                        continue;
                    };
                    let Some(gun) = guns.iter().min_by_key(|g| (g.d(def.toward), **g)).copied()
                    else {
                        continue;
                    };
                    let len = gun.d(def.toward).isqrt().max(1);
                    let (dx, dy) = (def.toward.0 - gun.0, def.toward.1 - gun.1);
                    let side = i as i32 * 3 - 1;
                    let post = Cell(
                        gun.0 + (dx * AHEAD - dy * side) / len,
                        gun.1 + (dy * AHEAD + dx * side) / len,
                    );
                    let post = (0..=3)
                        .flat_map(|r: i32| {
                            (-r..=r).flat_map(move |x| (-r..=r).map(move |y| (x, y)))
                        })
                        .map(|(x, y)| Cell(post.0 + x, post.1 + y))
                        .find(|p| t.map.walk(*p) && !t.map.obstruction(*p));
                    a.occupied.insert(id);
                    if let Some(p) = post
                        && u.pos.d(p) > 4
                    {
                        out.push((PRIORITY, Intent::Route(u, p, false)));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_opens_before_the_crowd_can_shoot() {
        assert_eq!(step(false, 20, Some(11), 2_000, 100), Step::Deploy);
        assert_eq!(step(false, 0, Some(15), 0, 0), Step::Free);
        assert_eq!(step(false, 2, Some(5), 200, 0), Step::Free, "a patrol");
        // Nobody gasses the own army.
        assert_eq!(step(false, 20, Some(9), 2_000, 1_500), Step::Free);
    }

    #[test]
    fn hunters_look_for_a_herd_away_from_guns() {
        let herd = |x: i32| (0..10).map(move |i| (Cell(x + i % 3, 40), 100));
        let two = herd(10).chain(herd(80)).collect::<Vec<_>>();
        let near = quarry(&two, &[], Cell(0, 40)).unwrap();
        assert!(near.0 < 20);
        // A gun beside the first group makes the second one the better goal.
        let far = quarry(&two, &[Cell(12, 42)], Cell(0, 40)).unwrap();
        assert!(far.0 >= 80);
        assert_eq!(quarry(&two[..5], &[], Cell(0, 40)), None, "a patrol");
    }

    #[test]
    fn a_column_is_a_group_of_tanks_on_the_road() {
        let home = Cell(0, 0);
        let road = [Cell(40, 0), Cell(42, 1), Cell(44, 2), Cell(80, 0)];
        assert!(column(&road, home).is_some_and(|p| p.0 < 50));
        assert_eq!(column(&road[..2], home), None, "two tanks");
        let camp = [Cell(4, 0), Cell(5, 0), Cell(6, 0), Cell(7, 0)];
        assert_eq!(column(&camp, home), None, "still at home");
    }

    #[test]
    fn it_closes_once_the_last_soldier_is_gone() {
        assert_eq!(step(true, 1, Some(6), 100, 900), Step::Hold);
        assert_eq!(step(true, 0, Some(16), 0, 0), Step::Hold);
        assert_eq!(step(true, 0, None, 0, 0), Step::Rise);
    }
}
