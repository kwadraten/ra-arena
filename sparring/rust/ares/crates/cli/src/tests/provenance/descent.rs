use super::*;
use crate::combat::Activity;
use crate::provenance::Descent;

#[derive(Default)]
struct Sim {
    run: Run,
    drops: Descent,
}

impl Sim {
    fn step(
        &mut self,
        n: u32,
        at: &[i32],
        signal: Option<usize>,
        ready: Option<usize>,
    ) -> Activity {
        let mut v = sample(n, None);
        for (j, &x) in at.iter().enumerate() {
            let key = format!("u{n}_{j}");
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(item(&key, "E1", x, "infantry"));
            if ready == Some(j) {
                v["actions"] = json!([{"id":"f","kind":"attack","unit":key,"target":"b"}]);
            }
        }
        let w = World::read(&v).unwrap();
        let r = &mut self.run;
        r.map.update(&w);
        let ids = r.registry.advance(&w, &r.book);
        let policy = Default::default();
        let intel = Intel::read(&w, &r.book, policy);
        let t = Turn {
            w: &w,
            map: &r.map,
            book: &r.book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let mut a = Activity::default();
        self.drops.observe(
            &t,
            signal.map(|_| (Cell(28, 7), 16, 176, "E1")),
            signal,
            &mut a,
        );
        assert!(a.drops.falling.iter().all(|id| a.occupied.contains(id)));
        assert!(a.drops.landed.keys().all(|id| !a.occupied.contains(id)));
        a
    }
}
#[test]
fn visible_aircraft_alone_or_newly_revealed_starting_force_never_suspends_orders() {
    for signal in [None, Some(0), Some(1), Some(25)] {
        let mut sim = Sim::default();
        sim.step(0, &[], None, None);
        assert!(sim.step(1, &[27, 28], signal, None).occupied.is_empty());
    }
    let mut sim = Sim::default();
    assert!(sim.step(1, &[27, 28], Some(8), None).occupied.is_empty());
    assert!(sim.step(4, &[27, 28], Some(8), None).occupied.is_empty());
}
#[test]
fn cohorts_age_independently_and_early_legal_attack_takes_precedence() {
    let mut sim = Sim::default();
    sim.step(0, &[], None, None);
    let a = sim.step(1, &[27, 28], Some(3), None);
    assert_eq!(a.occupied.len(), 2);
    for n in 2..=35 {
        let at: &[i32] = if n >= 5 { &[27, 28, 29] } else { &[27, 28] };
        let a = sim.step(n, at, (n < 9).then_some(3), (n == 3).then_some(0));
        let released = usize::from(n >= 3) + usize::from(n >= 32);
        assert_eq!(a.drops.landed.len(), released, "tick {n}");
        assert_eq!(a.occupied.len(), at.len() - released, "tick {n}");
    }
    assert_eq!(
        sim.step(36, &[27, 28, 29], None, None).drops.landed.len(),
        3
    );
    let a = sim.step(37, &[], None, None);
    assert!(a.drops.landed.is_empty() && a.occupied.is_empty());
}
#[test]
fn stationary_stacks_do_not_steal_an_existing_soldier_or_overflow_the_manifest() {
    let mut sim = Sim::default();
    sim.step(0, &[24], None, None);
    let a = sim.step(1, &[24, 27, 27, 31], Some(2), None);
    assert_eq!(a.occupied.len(), 2);
    assert!(!a.occupied.contains(&ares_tasks::Actor(1)));
    assert_eq!(
        sim.step(2, &[24, 27, 27, 31], Some(2), None).occupied.len(),
        2
    );
    assert!(sim.step(3, &[24, 27, 31], None, None).occupied.is_empty());
}
#[test]
fn moving_or_missing_actors_and_temporal_breaks_release_stale_assignments() {
    let mut sim = Sim::default();
    sim.step(0, &[], None, None);
    assert_eq!(sim.step(1, &[26, 30], Some(4), None).occupied.len(), 2);
    assert_eq!(sim.step(2, &[25, 30], Some(4), None).occupied.len(), 1);
    assert_eq!(sim.step(6, &[25, 30], Some(4), None).occupied.len(), 0);
}
