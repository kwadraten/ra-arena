//! Turns the Bayesian seat search into the runtime atlas. The announced map
//! size, the own start and public sightings are used, and the starting cells if
//! the playbook knows the map.
use crate::{
    geography::Geography,
    rules::{Book, Kind, Role},
    world::*,
};
use buro_strategy::seat::{Extent, SeatBelief};
use serde_json::Value;

const REFRESH: u32 = 64;
/// Rival units met this early are pickets or have just left their base.
const EARLY: u32 = 4_096;
/// Units met together count once.
const PARTY: i32 = 8 * 8;
/// Own fighters that stand on a guess and see no building settle it.
const WITNESS: usize = 3;
/// How far from the guess they may stand.
const STAND: i32 = 7 * 7;
/// Rival buildings this close keep the guess open.
const CLUE: i32 = 16 * 16;
/// Workers and buildings met at different places.
const TRACES: usize = 8;
/// Published seats besides the own one.
const SEATS: usize = 5;

#[derive(Default)]
pub struct Seats {
    extent: Option<Extent>,
    size: Option<(i32, i32)>,
    belief: Option<SeatBelief>,
    home: Option<Cell>,
    refreshed: u32,
    met: Vec<Cell>,
    traces: Vec<Cell>,
    /// The candidates are the starting cells of a known map.
    listed: bool,
}

/// What the playbook knows about the seats.
#[derive(Default)]
pub struct Known {
    pub starts: Vec<Cell>,
    /// The start that public duels put against the own one.
    pub rival: Option<Cell>,
    /// Water parts them, so soldiers seen on an island live there.
    pub sea: bool,
}

/// Places at which troops were met that count for the search.
const MET: usize = 6;

/// The building belongs to a base. Captured civil ones stand anywhere.
fn native(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Power | Kind::Radar | Kind::Lab | Kind::Repair | Kind::Superweapon | Kind::Dock
    )
}

impl Seats {
    pub fn announce(&mut self, info: &Value) {
        let side = |k: &str| num(&info["map"], k);
        if let (Some(w), Some(h)) = (side("width"), side("height")) {
            self.extent = Extent::new(w, h);
            self.size = self.extent.map(|_| (w, h));
        }
    }

    pub fn observe(&mut self, w: &World, book: &Book, map: &mut Geography, known: &Known) {
        if map.atlas.authored() {
            return;
        }
        map.atlas.rim = self.size;
        let Some(belief) = &mut self.belief else {
            // The opening is chosen before any search result exists.
            if let Some(extent) = self.extent {
                let home = (w.home.0, w.home.1);
                let starts: Vec<_> = known.starts.iter().map(|p| (p.0, p.1)).collect();
                let listed = SeatBelief::listed(&starts, home);
                self.listed = listed.is_some();
                self.home = Some(w.home);
                let mut belief = listed.unwrap_or_else(|| SeatBelief::new(extent, home));
                if let Some(p) = known.rival {
                    belief.favor((p.0, p.1));
                }
                self.belief = Some(belief);
            }
            return;
        };
        let sighting = w
            .targets
            .values()
            .filter(|o| w.hostile.contains(o.id))
            .filter_map(|o| {
                let rank = match book.kind(o.code) {
                    Kind::ConYard => 0,
                    Kind::Refinery | Kind::Factory | Kind::Barracks => 1,
                    _ => return None,
                };
                Some((rank, o.pos))
            })
            .min();
        let fixed = belief.confirmed().is_some();
        if let Some((rank, p)) = sighting
            && (rank == 0 || !fixed)
        {
            belief.confirm(Some((p.0, p.1)));
        } else if fixed || w.frame.saturating_sub(self.refreshed) < REFRESH {
            return;
        }
        // On a map with two starts there is nothing to search for.
        let certain = self.listed && belief.leads().len() == 1;
        map.atlas.unsettled = belief.confirmed().is_none() && !certain;
        self.refreshed = w.frame;
        let foes = || w.targets.values().filter(|o| w.hostile.contains(o.id));
        let clues = foes()
            .filter(|o| native(book.kind(o.code)))
            .map(|o| o.pos)
            .collect::<Vec<_>>();
        let troops = w
            .units
            .iter()
            .filter(|u| matches!(u.category, "vehicle" | "infantry"))
            .map(|u| u.pos)
            .collect::<Vec<_>>();
        let over = belief.search(|(x, y)| {
            // Cliffs and water around a guess are never lit, but a column that
            // stands there would have seen a base long ago.
            let at = Cell(x, y);
            if troops
                .iter()
                .filter(|p| p.d(at) <= STAND)
                .take(WITNESS)
                .count()
                == WITNESS
                && clues.iter().all(|p| p.d(at) > CLUE)
            {
                return true;
            }
            // A base covers a dozen cells in each direction, so six of nine
            // probes decide. Asking for all of them would keep a seat alive
            // whose far side the scout never lit or that touches the border.
            let seen = |dx: i32, dy: i32| map.age(Cell(x + dx, y + dy), w.frame).is_some();
            let probes = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (4 * i, 4 * j)));
            probes.filter(|(dx, dy)| seen(*dx, *dy)).count() >= 6
        });
        if over
            && self.listed
            && let (Some(extent), Some(home)) = (self.extent, self.home)
        {
            // The rival has moved away from every start.
            self.listed = false;
            *belief = SeatBelief::new(extent, (home.0, home.1));
        }
        for o in foes() {
            if (book.has_role(o.code, Role::Miner) || native(book.kind(o.code)))
                && o.pos.d(w.home) > 24 * 24
                && self.traces.len() < TRACES
                && self.traces.iter().all(|p| p.d(o.pos) > PARTY)
            {
                self.traces.push(o.pos);
                belief.trace((o.pos.0, o.pos.1));
            }
        }
        // Nobody walks from one island to the next.
        let settled = |o: &Object| {
            let s = book.profile(*o);
            self.listed && known.sea && !(s.naval || s.air || s.aircraft || s.amphibious)
        };
        let early = w.frame <= EARLY;
        if early || self.listed && known.sea {
            for o in foes() {
                if o.category != "building"
                    && (early || settled(o))
                    && o.pos.d(w.home) > 24 * 24
                    && self.met.len() < MET
                    && self.met.iter().all(|p| p.d(o.pos) > PARTY)
                {
                    self.met.push(o.pos);
                    belief.meet((o.pos.0, o.pos.1));
                }
            }
        }
        let seats = belief.seats(SEATS);
        map.atlas.leads = belief
            .leads()
            .into_iter()
            .map(|((x, y), mass)| (Cell(x, y), mass))
            .collect();
        let cell = |(x, y): (i32, i32)| Cell(x, y);
        // Do not turn a scout around for a marginally better alternative.
        let current = map
            .atlas
            .opposite
            .and_then(|p| seats.iter().find(|(q, _)| cell(*q).d(p) <= 36));
        let best = seats.first().map(|best| match current {
            Some(old) if old.1 * 3 >= best.1 * 2 => old.0,
            _ => best.0,
        });
        map.atlas.opposite = best.map(cell);
        map.atlas.starts = self
            .home
            .into_iter()
            .chain(seats.iter().map(|(p, _)| cell(*p)))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn view(frame: u32, enemies: Value, explored: Value) -> Value {
        json!({"tick":frame / 16,"frame":frame,"rally":[40,40],
            "units":[{"id":"u1","type":"SMCV","x":50,"y":90,"category":"vehicle"}],"buildings":[],
            "enemies":enemies,"neutralBuildings":[],"terrain":[],"exploredTerrain":explored,
            "actions":[],"production":[],"maxOrdersPerStep":32,"economy":{"credits":0}})
    }
    fn book() -> Book {
        crate::rules::tests::compile(
            "[BuildingTypes]\n1=GACNST\n2=GAPOWR\n[GACNST]\nConstructionYard=yes\nCost=3000\n[GAPOWR]\nPower=100\nCost=600",
        )
    }
    fn step(s: &mut Seats, g: &mut Geography, v: &Value) {
        let w = World::read(v).unwrap();
        g.update(&w);
        s.observe(&w, &book(), g, &Known::default());
    }

    #[test]
    fn a_seat_is_published_after_the_opening_and_moves_on_when_empty() {
        let (mut s, mut g) = (Seats::default(), Geography::default());
        s.announce(&json!({"map":{"width":80,"height":70}}));
        step(&mut s, &mut g, &view(0, json!([]), json!([])));
        assert_eq!(g.atlas.opposite, None);
        step(&mut s, &mut g, &view(64, json!([]), json!([])));
        let first = g.atlas.opposite.unwrap();
        assert_eq!(g.atlas.starts[0], Cell(50, 90));
        let rows: Vec<_> = (-12..=12)
            .map(|dy| json!({"x":first.0 - 12,"y":first.1 + dy,"cells":"0".repeat(25)}))
            .collect();
        step(&mut s, &mut g, &view(128, json!([]), json!(rows.clone())));
        // The explored rows are remembered terrain, not a live sighting.
        assert_eq!(g.atlas.opposite, Some(first));
        let live: Vec<_> = (-12..=12)
            .map(|dy| json!({"x":first.0 - 12,"y":first.1 + dy,"cells":"g".repeat(25)}))
            .collect();
        step(&mut s, &mut g, &view(192, json!([]), json!(live)));
        assert!(g.atlas.opposite.unwrap().d(first) > 100);
        assert!(g.atlas.unsettled);
    }

    #[test]
    fn a_seat_seen_from_one_side_only_is_given_up_as_well() {
        let (mut s, mut g) = (Seats::default(), Geography::default());
        s.announce(&json!({"map":{"width":80,"height":70}}));
        for frame in [0, 64] {
            step(&mut s, &mut g, &view(frame, json!([]), json!([])));
        }
        let first = g.atlas.opposite.unwrap();
        // The scout lit everything up to the center, and nothing behind it.
        let live: Vec<_> = (-12..=12)
            .map(|dy| json!({"x":first.0 - 12,"y":first.1 + dy,"cells":"g".repeat(13)}))
            .collect();
        step(&mut s, &mut g, &view(128, json!([]), json!(live)));
        assert_ne!(g.atlas.opposite, Some(first));
    }

    #[test]
    fn a_rival_yard_fixes_the_seat_but_a_power_plant_does_not() {
        for (code, fixed) in [("GACNST", true), ("GAPOWR", false)] {
            let (mut s, mut g) = (Seats::default(), Geography::default());
            s.announce(&json!({"map":{"width":80,"height":70}}));
            step(&mut s, &mut g, &view(0, json!([]), json!([])));
            let foe = json!([{"id":"e1","type":code,"x":70,"y":60,"category":"building"}]);
            step(&mut s, &mut g, &view(64, foe, json!([])));
            assert_eq!(g.atlas.opposite == Some(Cell(70, 60)), fixed, "{code}");
            step(&mut s, &mut g, &view(4096, json!([]), json!([])));
            assert_eq!(g.atlas.opposite == Some(Cell(70, 60)), fixed, "{code}");
        }
    }

    #[test]
    fn a_column_on_the_guess_settles_it_unless_a_rival_plant_stands_there() {
        for (plant, moves) in [(false, true), (true, false)] {
            let (mut s, mut g) = (Seats::default(), Geography::default());
            s.announce(&json!({"map":{"width":80,"height":70}}));
            for frame in [0, 64] {
                step(&mut s, &mut g, &view(frame, json!([]), json!([])));
            }
            let first = g.atlas.opposite.unwrap();
            let foe = if plant {
                json!([{"id":"e1","type":"GAPOWR","x":first.0 + 5,"y":first.1,"category":"building"}])
            } else {
                json!([])
            };
            let mut v = view(6_000, foe, json!([]));
            // Two men may be a patrol that has just arrived.
            for n in 0..2 {
                v["units"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":format!("t{n}"),"type":"E2",
                    "x":first.0 + n,"y":first.1 + 2,"category":"infantry"}));
            }
            step(&mut s, &mut g, &v);
            assert_eq!(g.atlas.opposite, Some(first), "two are not enough");
            v["frame"] = json!(6_064);
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"t9","type":"E2",
                "x":first.0 - 1,"y":first.1 + 1,"category":"infantry"}));
            step(&mut s, &mut g, &v);
            assert_eq!(g.atlas.opposite != Some(first), moves, "plant {plant}");
        }
    }

    /// A map whose four starts are known, seen at frame 9,600 with one enemy.
    fn charted(code: &str, category: &str, at: Cell, sea: bool, starts: &[Cell]) -> Geography {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=E2\n[VehicleTypes]\n1=DEST\n[E2]\nStrength=125\nCost=100\n\
             [DEST]\nStrength=600\nNaval=yes\nCost=1000\n",
        );
        let known = Known {
            starts: starts.to_vec(),
            rival: None,
            sea,
        };
        let (mut s, mut g) = (Seats::default(), Geography::default());
        s.announce(&json!({"map":{"width":80,"height":70}}));
        let foe = json!([{"id":"e1","type":code,"x":at.0,"y":at.1,"category":category}]);
        for (frame, foes) in [(0, json!([])), (9_600, foe)] {
            let v = view(frame, foes, json!([]));
            let w = World::read(&v).unwrap();
            g.update(&w);
            s.observe(&w, &book, &mut g, &known);
        }
        g
    }
    const STARTS: [Cell; 4] = [Cell(50, 90), Cell(70, 50), Cell(100, 60), Cell(80, 100)];

    #[test]
    fn soldiers_on_an_island_tell_which_start_is_taken() {
        let near = Cell(88, 96);
        let g = charted("E2", "infantry", near, true, &STARTS);
        assert_eq!(g.atlas.opposite, Some(STARTS[3]));
        assert_eq!(g.atlas.starts.len(), 4);
        assert!(g.atlas.unsettled, "no building was seen");
        // A ship may come from anywhere, and so may a soldier on dry land.
        let first = |code, category, sea| charted(code, category, near, sea, &STARTS).atlas.leads;
        let even = |v: Vec<(Cell, u64)>| v.iter().all(|x| x.1 == v[0].1);
        assert!(even(first("DEST", "vehicle", true)));
        assert!(even(first("E2", "infantry", false)));
        assert!(!even(first("E2", "infantry", true)));
    }

    #[test]
    fn with_two_starts_nothing_is_left_to_find() {
        let g = charted("DEST", "vehicle", Cell(20, 90), true, &STARTS[..2]);
        assert_eq!(g.atlas.opposite, Some(STARTS[1]));
        assert!(!g.atlas.unsettled);
        // Only the own start is listed, so the usual search goes on.
        let g = charted("DEST", "vehicle", Cell(20, 90), true, &STARTS[..1]);
        assert!(g.atlas.unsettled && g.atlas.leads.len() > 10);
    }

    #[test]
    fn without_an_announced_size_nothing_is_guessed() {
        for info in [json!({}), json!({"map":{"width":4,"height":70}})] {
            let (mut s, mut g) = (Seats::default(), Geography::default());
            s.announce(&info);
            for frame in [0, 64, 128] {
                step(&mut s, &mut g, &view(frame, json!([]), json!([])));
            }
            assert_eq!(g.atlas.opposite, None);
            assert!(g.atlas.starts.is_empty());
        }
    }
}
