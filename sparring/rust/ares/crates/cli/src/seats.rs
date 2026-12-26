//! Turns the Bayesian seat search into the runtime atlas. Only the announced
//! map size, the own start and public sightings are used. No map is known.
use crate::{
    geography::Geography,
    rules::{Book, Kind},
    world::*,
};
use ares_strategy::seat::{Extent, SeatBelief};
use serde_json::Value;

const REFRESH: u32 = 64;
/// Rival units met this early are pickets or have just left their base.
const EARLY: u32 = 4_096;
/// Units met together count once.
const PARTY: i32 = 8 * 8;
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
}

impl Seats {
    pub fn announce(&mut self, info: &Value) {
        let side = |k: &str| num(&info["map"], k);
        if let (Some(w), Some(h)) = (side("width"), side("height")) {
            self.extent = Extent::new(w, h);
            self.size = self.extent.map(|_| (w, h));
        }
    }

    pub fn observe(&mut self, w: &World, book: &Book, map: &mut Geography) {
        if map.atlas.authored() {
            return;
        }
        map.atlas.rim = self.size;
        let Some(belief) = &mut self.belief else {
            // The opening is chosen before any search result exists.
            if let Some(extent) = self.extent {
                self.home = Some(w.home);
                self.belief = Some(SeatBelief::new(extent, (w.home.0, w.home.1)));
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
        let known = belief.confirmed().is_some();
        if let Some((rank, p)) = sighting
            && (rank == 0 || !known)
        {
            belief.confirm(Some((p.0, p.1)));
        } else if known || w.frame.saturating_sub(self.refreshed) < REFRESH {
            return;
        }
        map.atlas.unsettled = belief.confirmed().is_none();
        self.refreshed = w.frame;
        belief.search(|(x, y)| {
            // A base covers a dozen cells in each direction, so six of nine
            // probes decide. Asking for all of them would keep a seat alive
            // whose far side the scout never lit or that touches the border.
            let seen = |dx: i32, dy: i32| map.age(Cell(x + dx, y + dy), w.frame).is_some();
            let probes = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (4 * i, 4 * j)));
            probes.filter(|(dx, dy)| seen(*dx, *dy)).count() >= 6
        });
        if w.frame <= EARLY {
            for o in w.targets.values().filter(|o| w.hostile.contains(o.id)) {
                if o.category != "building"
                    && o.pos.d(w.home) > 24 * 24
                    && self.met.len() < 6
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
        s.observe(&w, &book(), g);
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
