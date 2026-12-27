//! Carriers fire from one safe place. Their planes fly twenty-five cells, a
//! coil reaches seven, so a deck that is hit stood in the wrong water. All of
//! them attack the same house, and one that falls to the first wave is worth
//! more than a big one that is repaired between two waves.
use super::basin::Basin;
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    memory::Contact,
    world::{Cell, Object, text},
};
use ares_search::SCALE;
use ares_tasks::Actor;

/// Range of the planes.
pub(super) const DECK: i32 = 25;
/// Cells to keep beyond the reach of a tower and of a gun that drives.
const MARGIN: (i32, i32) = (3, 6);
/// The same when no water that calm has been found for this many frames. A
/// crowd on the beach would otherwise keep the decks in port for the rest of
/// the match, with one house left to bomb.
const CLOSE: (i32, i32) = (2, 2);
const NERVE: u32 = 900;
/// Cells around the calm water in which the decks gather before they come close.
const PORT: i32 = 5;
/// Waves that a house may take when guns are near. One deck after the other
/// only feeds the tanks on the beach.
const DASH: i64 = 3;
/// What the three planes of one deck do to a house, less those shot down.
const WAVE: i64 = 108;
/// What a house regains until the planes are back.
const MEND: i64 = 230;
/// Frames for which a place is kept.
const KEEP: u32 = 160;
/// Houses that are looked at before the decks wait for a better day.
const TRIES: usize = 8;

/// Another house than before, the toil it takes, its distance and its name.
type Rank<'a> = (bool, i64, i32, &'a str);

#[derive(Default)]
pub(super) struct Decks {
    /// The house that is under attack.
    mark: Option<Cell>,
    /// The water from which it is attacked, and when it was chosen.
    stand: Option<(u32, Cell)>,
    /// Since when no house could be reached from calm water.
    idle: Option<u32>,
    /// The present place is close to the guns.
    bold: bool,
    /// The calm water next to it, and whether all of them have left it.
    port: Option<Cell>,
    dash: bool,
}

/// The calm water closest to a place that is not calm.
fn port(sea: &Basin, place: Cell, calm: impl Fn(Cell) -> bool) -> Option<Cell> {
    (-18..=18)
        .flat_map(|x| (-18..=18).map(move |y| Cell(place.0 + x, place.1 + y)))
        .filter(|&c| sea.holds(c) && calm(c))
        .min_by_key(|&c| (c.d(place), c))
}

/// Whether the decks go, or go on. They leave together and with enough planes,
/// and the first gun that reaches one of them sends all of them back.
fn dashes(under_way: bool, gathered: bool, reached: bool, waves: i64) -> bool {
    !reached && (under_way || gathered && waves <= DASH)
}

fn afar(p: Cell, q: Cell, r: i32) -> bool {
    p.d(q) > r * r
}

/// Cells to keep to a gun. A tower never leaves its place, a tank drives up to
/// the beach. Rockets that outrange every safe place are left to the screen.
fn berth(tower: bool, reach: i32, (fixed, drives): (i32, i32)) -> i32 {
    let more = if tower { fixed } else { drives };
    (reach.max(1) + more).min(15)
}

/// Waves until a house of this health falls.
fn waves(decks: usize, health: i64) -> i64 {
    let wave = decks as i64 * WAVE;
    if health <= wave {
        return 1;
    }
    let net = wave - MEND;
    if net <= 0 {
        return 60;
    }
    (1 + (health - wave + net - 1) / net).min(60)
}

/// Water from which the planes reach the house and no gun reaches the deck.
fn stand(sea: &Basin, house: Cell, calm: impl Fn(Cell) -> bool, from: Cell) -> Option<Cell> {
    let r = DECK - 1;
    (-r..=r)
        .flat_map(|x| (-r..=r).map(move |y| Cell(house.0 + x, house.1 + y)))
        .filter(|&c| !afar(c, house, r) && sea.holds(c))
        .filter(|&c| calm(c))
        .min_by_key(|&c| (c.d(from), c))
}

/// What a wave on a house that nobody sees any more costs in addition. It may
/// have been sold, and nobody watches its health.
const GUESS: i64 = 12;

/// Enemy houses that were seen once and lie in the dark now. The planes find
/// them again if a deck may fire at a cell.
fn dark<'a>(t: &'a Turn, decks: &[(Actor, Object)]) -> Vec<&'a Contact> {
    if !t.policy.knobs.on("blind-fire") || !decks.iter().all(|x| x.1.can("fire_ground")) {
        return vec![];
    }
    (t.intel.knowledge.contacts.iter())
        .filter(|c| c.fixed && c.quality < 100 && !t.map.visible(c.cell))
        .collect()
}

/// The order against the house at `mark`. The view has room for a limited
/// number of targets, so a house in sight may lack an offer as well.
fn strike<'a>(t: &Turn<'_, 'a>, u: Object<'a>, mark: Cell, seen: Option<&str>) -> Option<Shot<'a>> {
    if afar(u.pos, mark, DECK) {
        return None;
    }
    if let Some(id) = seen {
        let offer =
            t.w.actions(u)
                .find(|a| text(a, "kind") == "attack" && text(a, "target") == id);
        if let Some(a) = offer {
            return Some(Shot(Intent::Offered(a), "deck_strike"));
        }
        if !t.w.rationed {
            return None;
        }
    }
    (t.policy.knobs.on("blind-fire") && u.can("fire_ground"))
        .then_some(Shot(Intent::Shell(u, mark), "deck_blind"))
}

/// An order and the name under which it is counted.
struct Shot<'a>(Intent<'a>, &'static str);

impl Decks {
    /// Whether the decks have something to do.
    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        sea: &Basin,
        decks: &[(Actor, Object<'a>)],
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) -> bool {
        if decks.is_empty() {
            *self = Self::default();
            return false;
        }
        let careful = t.policy.knobs.on("deck-shore");
        // The cell of a gun, what to keep to it, and what to keep at least.
        let guns: Vec<(Cell, i32, i32)> = t
            .intel
            .targets
            .iter()
            .filter(|e| careful && e.enemy && e.danger > 0 && !e.stats.air && !e.stats.naval)
            .map(|e| {
                let reach = e.stats.primary.range / SCALE;
                let tower = e.stats.building;
                (
                    e.center(),
                    berth(tower, reach, MARGIN),
                    berth(tower, reach, CLOSE),
                )
            })
            .collect();
        let n = decks.len() as i32;
        let sum = decks
            .iter()
            .fold((0, 0), |a, x| (a.0 + x.1.pos.0, a.1 + x.1.pos.1));
        let middle = Cell(sum.0 / n, sum.1 / n);
        let now = t.w.frame;
        let dark = dark(t, decks);
        let stands = |p: Cell| {
            let mut houses = t.intel.targets.iter();
            houses.any(|e| e.enemy && e.stats.building && e.center() == p)
                || dark.iter().any(|c| c.cell == p)
        };
        let calm = |c: Cell, bold: bool| {
            (guns.iter()).all(|&(g, far, near)| afar(c, g, if bold { near } else { far }))
        };
        let bold = self.bold;
        let safe = |c: Cell| calm(c, bold);
        if !self.mark.is_some_and(stands)
            || self
                .stand
                .is_none_or(|(at, c)| now.saturating_sub(at) >= KEEP || !safe(c))
        {
            let mut houses: Vec<(Rank, Cell)> = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.stats.building)
                .map(|e| {
                    let p = e.center();
                    let way = i64::from((middle.d(p).isqrt() - DECK).max(0));
                    let rank =
                        i64::from(super::pack::worth(t.book.kind(e.object.code), e.danger > 0));
                    let left = i64::from(e.stats.full.max(1))
                        * i64::from(e.object.hp.unwrap_or(100).max(1))
                        / 100;
                    let toil = if t.policy.knobs.on("deck-volley") {
                        waves(decks.len(), left) * 10 + rank * 3
                    } else {
                        rank * 5
                    };
                    let key = (self.mark != Some(p), toil + way, middle.d(p), e.object.id);
                    (key, p)
                })
                .collect();
            houses.extend(dark.iter().map(|c| {
                let s = t.book.get(&c.code, &c.category, 0, None);
                let way = i64::from((middle.d(c.cell).isqrt() - DECK).max(0));
                let armed = s.primary.base > 0;
                let rank = i64::from(super::pack::worth(t.book.kind(&c.code), armed));
                let toil = if t.policy.knobs.on("deck-volley") {
                    waves(decks.len(), i64::from(s.full.max(1))) * 10 + rank * 3
                } else {
                    rank * 5
                };
                let key = (
                    self.mark != Some(c.cell),
                    toil + way + GUESS,
                    middle.d(c.cell),
                    c.owner.as_str(),
                );
                (key, c.cell)
            }));
            houses.sort_unstable();
            let search = |bold: bool| {
                let near = houses.iter().take(TRIES);
                near.copied()
                    .find_map(|(_, p)| Some((p, stand(sea, p, |c| calm(c, bold), middle)?)))
            };
            let mut next = search(false);
            self.bold = false;
            if next.is_some() || houses.is_empty() {
                self.idle = None;
            } else if now.saturating_sub(*self.idle.get_or_insert(now)) >= NERVE
                && t.policy.knobs.on("deck-nerve")
            {
                next = search(true);
                self.bold = next.is_some();
            }
            self.mark = next.map(|x| x.0);
            self.stand = next.map(|x| (now, x.1));
            self.port = next
                .filter(|_| self.bold)
                .and_then(|x| port(sea, x.1, |c| calm(c, false)));
        }
        let bold = self.bold;
        let safe = |c: Cell| calm(c, bold);
        let (Some(mark), Some((_, place))) = (self.mark, self.stand) else {
            return false;
        };
        let house = t
            .intel
            .targets
            .iter()
            .find(|e| e.enemy && e.stats.building && e.center() == mark);
        if bold {
            let left = house.map_or(1_000, |e| {
                let hp = i64::from(e.object.hp.unwrap_or(100).max(1));
                i64::from(e.stats.full.max(1)) * hp / 100
            });
            let port = self.port.unwrap_or(place);
            self.dash = dashes(
                self.dash,
                decks.iter().all(|x| !afar(x.1.pos, port, PORT)),
                decks.iter().any(|x| !safe(x.1.pos)),
                waves(decks.len(), left),
            );
            if !self.dash {
                for &(id, u) in decks {
                    tasks.occupied.insert(id);
                    if afar(u.pos, port, 3) {
                        tasks.events.push("deck_gather");
                        out.push((216, Intent::Route(u, port, false)));
                    }
                }
                return true;
            }
        } else {
            self.dash = false;
        }
        for &(id, u) in decks {
            tasks.occupied.insert(id);
            let hit = strike(t, u, mark, house.map(|e| e.object.id));
            match hit {
                Some(Shot(order, name)) if safe(u.pos) => {
                    tasks.events.push(name);
                    out.push((216, order));
                }
                _ if !safe(u.pos) || afar(u.pos, place, 3) => {
                    tasks.events.push("deck_move");
                    out.push((216, Intent::Route(u, place, false)));
                }
                _ => {}
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{strategic::Intel, tracking::Registry, world::World};
    use serde_json::json;

    #[test]
    fn a_tower_keeps_a_deck_away_less_than_a_tank() {
        assert_eq!(berth(true, 7, MARGIN), 10);
        assert!(berth(true, 5, MARGIN) < berth(false, 5, MARGIN));
        assert!(berth(false, 18, MARGIN) < DECK, "some water must be left");
        assert!(berth(false, 5, CLOSE) < berth(false, 5, MARGIN));
        assert!(berth(false, 5, CLOSE) > 5, "still out of reach");
    }

    #[test]
    fn a_small_gun_falls_at_once_and_a_big_house_is_repaired() {
        assert_eq!(waves(4, 400), 1);
        assert_eq!(waves(4, 600), 2);
        assert!(waves(4, 1_000) > waves(4, 600));
        // One wave of two decks is mended before the next one arrives.
        assert_eq!(waves(2, 1_000), 60);
        assert_eq!(waves(2, 100), 1);
        assert_eq!(waves(0, 400), 60);
    }

    /// A carrier at (5, 5), a lab that was seen at (15, 5), and orders for
    /// this many other targets.
    fn bombs(offers: usize, able: bool, lit: bool, shown: bool, ablate: bool) -> Vec<String> {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=CARRIER\n[BuildingTypes]\n1=NATECH\n\
             [CARRIER]\nStrength=800\nNaval=yes\n[NATECH]\nStrength=500\nTechLevel=8\n",
        );
        let can = if able { "fire_ground" } else { "march" };
        // Row five is sea and land. A letter means that the cell is in sight.
        let row: String = (0..30).map(|_| if lit { 'g' } else { '0' }).collect();
        let aims = |i| json!({"id":format!("o{i}"),"kind":"attack","unit":"z","target":"e"});
        let lab =
            json!([{"id":"e","type":"NATECH","category":"building","x":15,"y":5,"health":100}]);
        let view = json!({"tick":1,"frame":16,"rally":[5,5],"buildings":[],"terrain":[],
            "units":[{"id":"c","type":"CARRIER","category":"vehicle","x":5,"y":5,"health":100,
                "capabilities":[can]}],
            "neutralBuildings":[],"production":[],"exploredTerrain":[{"x":0,"y":5,"cells":row}],
            "actions":(0..offers).map(aims).collect::<Vec<_>>(),
            "enemies":if shown { lab } else { json!([]) }});
        let w = World::read(&view).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = Registry::default().advance(&w, &book);
        let mut intel = Intel::read(&w, &book, Default::default());
        let mut c = Contact::house("NATECH", Cell(15, 5));
        c.quality = 60;
        intel.knowledge.contacts.push(c);
        let mut args = vec![];
        if ablate {
            args = ["--ablate", "blind-fire"].map(Into::into).to_vec();
        }
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy: crate::options::Options::parse(args).unwrap().policy,
        };
        let u = w.units[0];
        let decks = [(ids.id(u), u)];
        let known = dark(&t, &decks);
        let seen = shown.then_some("e");
        let mark = if shown {
            Some(Cell(15, 5))
        } else {
            known.first().map(|c| c.cell)
        };
        let shot = mark.and_then(|m| strike(&t, u, m, seen));
        let plan = shot.into_iter().map(|s| (216, s.0)).collect();
        crate::execute::resolve(&w, plan)
    }

    #[test]
    fn a_house_in_the_dark_is_bombed_by_its_cell() {
        assert_eq!(
            bombs(0, true, false, false, false),
            ["r:1:fire_ground:c:15:5"]
        );
        assert!(
            bombs(0, true, true, false, false).is_empty(),
            "the cell is in sight and empty"
        );
        assert!(
            bombs(0, false, false, false, false).is_empty(),
            "an old referee"
        );
        assert!(
            bombs(0, true, false, false, true).is_empty(),
            "switched off"
        );
    }

    #[test]
    fn a_house_in_sight_needs_the_cell_only_when_the_view_is_full() {
        assert!(
            bombs(10, true, true, true, false).is_empty(),
            "no offer means no shot"
        );
        assert_eq!(
            bombs(384, true, true, true, false),
            ["r:1:fire_ground:c:15:5"]
        );
    }

    /// The places chosen at these frames. The last house lies at (30, 5), the
    /// sea ends at x = 9, and `crowd` conscripts stand on the beach.
    fn places(frames: &[u32], crowd: i32, ablate: bool) -> Vec<(Option<Cell>, bool)> {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=CARRIER\n[InfantryTypes]\n1=E2\n[BuildingTypes]\n1=NATECH\n\
             [CARRIER]\nStrength=800\nNaval=yes\n[NATECH]\nStrength=500\nTechLevel=8\n\
             [E2]\nStrength=125\nCost=100\nPrimary=Gun\n\
             [Gun]\nDamage=15\nROF=20\nRange=4\nWarhead=W\n\
             [W]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n",
        );
        let mut args = vec![];
        if ablate {
            args = ["--ablate", "deck-nerve"].map(Into::into).to_vec();
        }
        let policy = crate::options::Options::parse(args).unwrap().policy;
        let mut enemies =
            vec![json!({"id":"e","type":"NATECH","category":"building","x":30,"y":5,"health":100})];
        enemies.extend((0..crowd).map(|i| {
            json!({"id":format!("m{i}"),"type":"E2","category":"infantry","x":14,"y":i,"health":100})
        }));
        let mut decks = Decks::default();
        let mut sea = Basin::default();
        frames
            .iter()
            .map(|&f| {
                let view = json!({"tick":f / 16,"frame":f,"rally":[5,5],"buildings":[],
                    "terrain":[],"units":[{"id":"c","type":"CARRIER","category":"vehicle","x":1,
                        "y":5,"health":100,"capabilities":["march"]}],
                    "neutralBuildings":[],"production":[],"actions":[],"enemies":enemies,
                    "exploredTerrain":(0..40).map(|y| json!({"x":0,"y":y,"cells":
                        format!("{}{}", "2".repeat(10), "0".repeat(30))})).collect::<Vec<_>>()});
                let w = World::read(&view).unwrap();
                let mut map = crate::geography::Geography::default();
                map.update(&w);
                let ids = Registry::default().advance(&w, &book);
                let intel = Intel::read(&w, &book, policy);
                let t = Turn {
                    w: &w,
                    ids: &ids,
                    intel: &intel,
                    map: &map,
                    book: &book,
                    policy,
                };
                sea.survey(&t, Cell(1, 5));
                let u = w.units[0];
                decks.plan(
                    &t,
                    &sea,
                    &[(ids.id(u), u)],
                    &mut Default::default(),
                    &mut vec![],
                );
                (decks.stand.map(|x| x.1), decks.bold)
            })
            .collect()
    }

    #[test]
    fn a_crowd_on_the_beach_does_not_hold_the_decks_for_ever() {
        let p = places(&[1_600, 1_760, 2_400, 2_560, 2_720], 12, false);
        assert_eq!(p[0], (None, false));
        assert_eq!(p[2], (None, false), "not yet");
        let (at, bold) = p[3];
        assert!(bold && at.is_some_and(|c| (6..=7).contains(&c.0)), "{at:?}");
        assert!(p[4].1, "and it stays there");
        let off = places(&[1_600, 1_760, 2_400, 2_560, 9_000], 12, true);
        assert!(off.iter().all(|x| x.0.is_none()), "switched off");
    }

    #[test]
    fn decks_leave_calm_water_together_and_return_together() {
        assert!(!dashes(false, false, false, 1), "somebody is missing");
        assert!(!dashes(false, true, false, DASH + 1), "too few of them");
        assert!(dashes(false, true, false, DASH));
        assert!(dashes(true, false, false, 60), "under way");
        assert!(!dashes(true, true, true, 1), "a gun reaches one of them");
    }

    #[test]
    fn an_empty_beach_needs_no_nerve() {
        let p = places(&[1_600, 9_000], 0, false);
        assert!(p.iter().all(|x| x.0.is_some() && !x.1));
    }
}
