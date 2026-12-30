//! Bayesian search for the rival's starting seat on an uncharted map.
//! The prior mixes the usual map symmetries with an even background. Looking
//! at a seat and finding nothing removes its mass, so the next best guess and
//! the order of the remaining visits follow from the same posterior.

/// Probabilities are parts per million and always sum to about [`UNIT`].
pub const UNIT: u64 = 1_000_000;
/// Distance between two neighboring hypotheses, in cells.
const STEP: i32 = 4;
/// Reach of a symmetry guess, in cells.
const SPREAD: i32 = 9;
/// Starting seats are never this close to each other.
const APART: i32 = 24;
/// Width of the border that cannot hold a base.
const BORDER: i32 = 7;
/// Usual distance of early pickets from their own base.
const NEAR: i32 = 18;
/// Usual distance of a worker or a building from the middle of its base.
const WORK: i32 = 20;
/// Two published seats describe different bases.
const DISTINCT: i32 = 18;

type Cell = (i32, i32);

fn distance2(a: Cell, b: Cell) -> i32 {
    (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2)
}

/// Playable size as announced by the host, in map cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub width: i32,
    pub height: i32,
}

impl Extent {
    pub fn new(width: i32, height: i32) -> Option<Self> {
        ((16..=256).contains(&width) && (16..=256).contains(&height))
            .then_some(Self { width, height })
    }
    /// The isometric diamond, less a margin on every side.
    fn holds(self, (x, y): Cell, margin: i32) -> bool {
        let row = x + y;
        row > self.width + margin
            && row <= self.width + 2 * self.height - margin
            && (x - y).abs() < self.width - margin
    }
    /// Point reflection, left-right mirror, top-bottom mirror, both quarter
    /// turns and both diagonal mirrors. The last four act on the diamond that
    /// is scaled to a square, as maps for four and more players use them.
    fn images(self, (x, y): Cell) -> [Cell; 7] {
        let far = self.width + self.height + 1;
        let across = (x + y - far) * self.width / self.height;
        let down = (x - y) * self.height / self.width;
        let at = |a: i32, b: i32| ((b + far + a) / 2, (b + far - a) / 2);
        [
            (far - x, far - y),
            (y, x),
            (far - y, far - x),
            at(-across, down),
            at(across, -down),
            at(across, down),
            at(-across, -down),
        ]
    }
    /// Relative frequency of seats at this distance from the middle. They lie
    /// near the border or, on some large maps, right in the center.
    fn ring(self, (x, y): Cell) -> u64 {
        let far = self.width + self.height + 1;
        let twentieths =
            ((x - y).abs() * 20 / self.width).max((x + y - far).abs() * 20 / self.height);
        match twentieths {
            0..=4 => 8,
            5..=8 => 3,
            _ => 10,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Guess {
    at: Cell,
    mass: u64,
    cleared: bool,
}

/// Weight of a published pairing against a start that nobody mentions.
const FIXTURE: u64 = 12;

#[derive(Clone, Debug, Default)]
pub struct SeatBelief {
    guesses: Vec<Guess>,
    confirmed: Option<Cell>,
}

impl SeatBelief {
    pub fn new(extent: Extent, home: Cell) -> Self {
        // Point reflection and the left-right mirror describe most duels.
        let images = extent.images(home);
        let weights = [36_u64, 26, 18, 12, 12, 5, 5];
        let mut guesses = Vec::new();
        let limit = extent.width + extent.height;
        for x in (0..limit).step_by(STEP as usize) {
            for y in (0..limit).step_by(STEP as usize) {
                let at = (x, y);
                if !extent.holds(at, 2 * BORDER) || distance2(at, home) < APART * APART {
                    continue;
                }
                let mut mass = extent.ring(at);
                for (image, weight) in images.into_iter().zip(weights) {
                    if distance2(image, home) < APART * APART {
                        continue;
                    }
                    let d = i64::from(distance2(image, at));
                    let reach = i64::from(SPREAD * SPREAD);
                    // Rational kernel: exact, monotone and heavy-tailed.
                    mass += weight * 40 * reach as u64 / (reach + d * d / reach) as u64;
                }
                guesses.push(Guess {
                    at,
                    mass,
                    cleared: false,
                });
            }
        }
        let mut belief = Self {
            guesses,
            confirmed: None,
        };
        belief.normalize();
        belief
    }

    /// The starting cells of the map are known, so the rival has one of them.
    /// All of them are equally likely until something is seen. Nothing comes
    /// back if no other start is left.
    pub fn listed(starts: &[Cell], home: Cell) -> Option<Self> {
        let guesses: Vec<Guess> = starts
            .iter()
            .filter(|&&at| distance2(at, home) >= APART * APART)
            .map(|&at| Guess {
                at,
                mass: 1,
                cleared: false,
            })
            .collect();
        if guesses.is_empty() {
            return None;
        }
        let mut belief = Self {
            guesses,
            confirmed: None,
        };
        belief.normalize();
        Some(belief)
    }

    /// Public fixtures usually put the rival on this start. It counts as much
    /// as a dozen others, and one empty look at it takes all of that away.
    pub fn favor(&mut self, at: Cell) {
        let usual = |g: &&mut Guess| distance2(g.at, at) <= 5 * 5;
        for g in self.guesses.iter_mut().filter(usual) {
            g.mass *= FIXTURE;
        }
        self.normalize();
    }

    fn normalize(&mut self) {
        let sum: u64 = self.guesses.iter().map(|g| g.mass).sum();
        if sum == 0 {
            // Everything has been searched. The rival moved or a sample was
            // misleading, so start over with an even distribution.
            for g in &mut self.guesses {
                g.cleared = false;
                g.mass = 1;
            }
            let n = self.guesses.len().max(1) as u64;
            for g in &mut self.guesses {
                g.mass = UNIT / n;
            }
            return;
        }
        for g in &mut self.guesses {
            g.mass = (g.mass * UNIT / sum).max(u64::from(!g.cleared));
        }
    }

    /// `empty` reports that a cell has been observed without a rival base.
    /// Returns whether nothing was left, so that the search starts over.
    pub fn search(&mut self, empty: impl Fn(Cell) -> bool) -> bool {
        if self.confirmed.is_some() {
            return false;
        }
        let mut changed = false;
        for g in &mut self.guesses {
            if !g.cleared && empty(g.at) {
                g.cleared = true;
                g.mass = 0;
                changed = true;
            }
        }
        let over = self.guesses.iter().all(|g| g.cleared);
        if changed {
            self.normalize();
        }
        over
    }

    /// A rival soldier or vehicle in the field. Early on most of them stand
    /// near their own base, the others may be anywhere.
    pub fn meet(&mut self, at: Cell) {
        self.weigh(at, NEAR, 4);
    }

    /// A rival worker, or a building that produces nothing. Both stay close to
    /// a base for the whole game, so they count far more than a soldier.
    pub fn trace(&mut self, at: Cell) {
        self.weigh(at, WORK, 24);
    }

    fn weigh(&mut self, at: Cell, near: i32, gain: u64) {
        if self.confirmed.is_some() {
            return;
        }
        let reach = u64::from(near.unsigned_abs().pow(2));
        for g in &mut self.guesses {
            let d = u64::from(distance2(g.at, at).unsigned_abs());
            g.mass = g.mass * (reach + gain * reach * reach / (reach + d)) / reach;
        }
        self.normalize();
    }

    /// A rival production building ends the search until it is lost again.
    pub fn confirm(&mut self, at: Option<Cell>) {
        if at.is_some() {
            self.confirmed = at;
        }
    }

    pub fn confirmed(&self) -> Option<Cell> {
        self.confirmed
    }

    /// Probability mass within one base radius of a hypothesis.
    fn support(&self, at: Cell) -> u64 {
        self.guesses
            .iter()
            .filter(|g| distance2(g.at, at) <= SPREAD * SPREAD)
            .map(|g| g.mass)
            .sum()
    }

    /// Every open hypothesis with the mass a visit would settle.
    pub fn leads(&self) -> Vec<(Cell, u64)> {
        if self.confirmed.is_some() {
            return Vec::new();
        }
        self.guesses
            .iter()
            .filter(|g| g.mass > 0)
            .map(|g| (g.at, self.support(g.at)))
            .collect()
    }

    /// The most probable separate seats, best first, with their local mass.
    pub fn seats(&self, limit: usize) -> Vec<(Cell, u64)> {
        if let Some(at) = self.confirmed {
            return vec![(at, UNIT)];
        }
        let mut order: Vec<_> = self
            .guesses
            .iter()
            .filter(|g| g.mass > 0)
            .map(|g| {
                (
                    std::cmp::Reverse(self.support(g.at)),
                    std::cmp::Reverse(g.mass),
                    g.at,
                )
            })
            .collect();
        order.sort_unstable();
        let mut out: Vec<(Cell, u64)> = Vec::new();
        for (support, _, at) in order {
            if out.len() >= limit {
                break;
            }
            if out
                .iter()
                .all(|(q, _)| distance2(*q, at) >= DISTINCT * DISTINCT)
            {
                out.push((at, support.0));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extent() -> Extent {
        Extent::new(80, 70).unwrap()
    }
    const HOME: Cell = (50, 90);

    #[test]
    fn the_first_guess_is_a_symmetric_seat_far_from_home() {
        let b = SeatBelief::new(extent(), HOME);
        let seats = b.seats(4);
        let images = extent().images(HOME);
        assert!(
            images[..2]
                .iter()
                .any(|p| distance2(*p, seats[0].0) <= SPREAD * SPREAD),
            "{seats:?} {images:?}"
        );
        for (p, _) in &seats {
            assert!(distance2(*p, HOME) >= APART * APART);
        }
        for (i, (a, _)) in seats.iter().enumerate() {
            for (b, _) in &seats[i + 1..] {
                assert!(distance2(*a, *b) >= DISTINCT * DISTINCT);
            }
        }
    }

    #[test]
    fn an_empty_seat_moves_the_mass_elsewhere() {
        let mut b = SeatBelief::new(extent(), HOME);
        let first = b.seats(1)[0].0;
        b.search(|p| distance2(p, first) <= 14 * 14);
        let next = b.seats(1)[0];
        assert!(distance2(next.0, first) > 14 * 14);
        assert!(next.1 > 0);
        let total: u64 = b.guesses.iter().map(|g| g.mass).sum();
        assert!((UNIT * 9 / 10..=UNIT * 11 / 10).contains(&total), "{total}");
    }

    #[test]
    fn a_list_of_starts_leaves_the_others_and_is_exhausted_by_visits() {
        let starts = [(56, 99), (100, 58), (134, 98), (106, 141)];
        let mut b = SeatBelief::listed(&starts, (57, 106)).unwrap();
        assert_eq!(b.seats(5).len(), 3, "not the own one");
        // Workers are met beside the third of them.
        b.trace((89, 135));
        assert_eq!(b.seats(1)[0].0, (106, 141));
        assert!(b.seats(1)[0].1 > UNIT / 2);
        assert!(!b.search(|p| p == (106, 141)));
        assert!(b.seats(5).iter().all(|(p, _)| *p != (106, 141)));
        assert!(b.search(|_| true), "nothing is left");
        assert!(SeatBelief::listed(&starts[..1], (57, 106)).is_none());
    }

    #[test]
    fn a_published_pairing_is_the_first_guess_until_somebody_looks() {
        let starts = [(39, 82), (88, 34), (151, 119), (146, 76)];
        let mut b = SeatBelief::listed(&starts, HOME).unwrap();
        b.favor((146, 76));
        assert_eq!(b.seats(1)[0].0, (146, 76));
        assert!(b.leads().len() == 3, "the others stay possible");
        b.search(|p| p == (146, 76));
        assert!(b.seats(3).iter().all(|(p, _)| *p != (146, 76)));
        // A start that is not on the list changes nothing.
        let before = b.leads();
        b.favor((10, 10));
        assert_eq!(b.leads(), before);
    }

    #[test]
    fn a_sighting_overrides_the_prior_and_stays() {
        let mut b = SeatBelief::new(extent(), HOME);
        b.confirm(Some((95, 80)));
        b.confirm(None);
        b.search(|_| true);
        assert_eq!(b.seats(3), vec![((95, 80), UNIT)]);
    }

    #[test]
    fn a_picket_draws_the_search_to_its_surroundings() {
        let mut b = SeatBelief::new(extent(), HOME);
        let near = |b: &SeatBelief, at: Cell| -> u64 {
            b.leads()
                .iter()
                .filter(|(p, _)| distance2(*p, at) <= 15 * 15)
                .map(|x| x.1)
                .max()
                .unwrap_or(0)
        };
        let (post, far) = ((75, 125), b.seats(1)[0].0);
        let (before, rest) = (near(&b, post), near(&b, far));
        b.meet(post);
        assert!(near(&b, post) > before * 3 / 2);
        assert!(near(&b, far) < rest);
        // Searched ground stays searched.
        b.search(|p| distance2(p, post) <= 14 * 14);
        b.meet(post);
        assert!(b.leads().iter().all(|(p, _)| distance2(*p, post) > 14 * 14));
        b.confirm(Some((95, 80)));
        b.meet(post);
        assert_eq!(b.seats(1)[0].0, (95, 80));
    }

    #[test]
    fn a_quarter_turn_stays_on_a_map_that_is_not_square() {
        let e = Extent::new(90, 110).unwrap();
        let home = (39, 82);
        for image in e.images(home) {
            assert!(e.holds(image, 0), "{image:?}");
        }
        // Two quarter turns make the point reflection.
        let turned = e.images(e.images(home)[3])[3];
        assert!(distance2(turned, e.images(home)[0]) <= 8, "{turned:?}");
    }

    #[test]
    fn leads_shrink_with_the_search_and_end_with_a_sighting() {
        let mut b = SeatBelief::new(extent(), HOME);
        let before = b.leads();
        let first = b.seats(1)[0].0;
        b.search(|p| distance2(p, first) <= 14 * 14);
        let after = b.leads();
        assert!(!after.is_empty() && after.len() < before.len());
        assert!(after.iter().all(|(p, _)| distance2(*p, first) > 14 * 14));
        b.confirm(Some((95, 80)));
        assert!(b.leads().is_empty());
    }

    #[test]
    fn a_fully_searched_map_starts_over_instead_of_failing() {
        let mut b = SeatBelief::new(extent(), HOME);
        b.search(|_| true);
        assert!(!b.seats(2).is_empty());
    }

    #[test]
    fn a_centered_home_does_not_mirror_onto_itself() {
        let e = extent();
        let middle = (e.width + e.height) / 2;
        let b = SeatBelief::new(e, (middle, middle));
        for (p, _) in b.seats(3) {
            assert!(distance2(p, (middle, middle)) >= APART * APART);
        }
    }

    #[test]
    fn implausible_sizes_are_rejected() {
        for (w, h) in [(0, 70), (80, -1), (600, 70), (15, 40)] {
            assert_eq!(Extent::new(w, h), None, "{w}x{h}");
        }
    }

    #[test]
    fn a_worker_moves_the_belief_more_than_a_soldier() {
        let at = (30, 60);
        let near = |b: &SeatBelief| b.support(at);
        let base = SeatBelief::new(extent(), HOME);
        let (mut soldier, mut worker) = (base.clone(), base.clone());
        soldier.meet(at);
        worker.trace(at);
        assert!(near(&base) < near(&soldier));
        assert!(near(&soldier) < near(&worker));
        // A place that has been searched stays empty.
        let mut searched = base;
        searched.search(|p| distance2(p, at) <= SPREAD * SPREAD);
        searched.trace(at);
        assert_eq!(searched.support(at), 0);
    }

    #[test]
    fn a_confirmed_seat_ignores_later_traces() {
        let mut b = SeatBelief::new(extent(), HOME);
        b.confirm(Some((40, 60)));
        b.trace((90, 40));
        assert_eq!(b.seats(3), vec![((40, 60), UNIT)]);
    }
}
