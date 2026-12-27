//! Carriers fire from one safe place. Their planes fly twenty-five cells, a
//! coil reaches seven, so a deck that is hit stood in the wrong water. All of
//! them attack the same house, and one that falls to the first wave is worth
//! more than a big one that is repaired between two waves.
use super::basin::Basin;
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    world::{Cell, Object, text},
};
use ares_search::SCALE;
use ares_tasks::Actor;

/// Range of the planes.
pub(super) const DECK: i32 = 25;
/// Cells to keep beyond the reach of a tower and of a gun that drives.
const MARGIN: (i32, i32) = (3, 6);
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
}

fn afar(p: Cell, q: Cell, r: i32) -> bool {
    p.d(q) > r * r
}

/// Cells to keep to a gun. A tower never leaves its place, a tank drives up to
/// the beach. Rockets that outrange every safe place are left to the screen.
fn berth(tower: bool, reach: i32) -> i32 {
    let more = if tower { MARGIN.0 } else { MARGIN.1 };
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
fn stand(sea: &Basin, house: Cell, guns: &[(Cell, i32)], from: Cell) -> Option<Cell> {
    let r = DECK - 1;
    (-r..=r)
        .flat_map(|x| (-r..=r).map(move |y| Cell(house.0 + x, house.1 + y)))
        .filter(|&c| !afar(c, house, r) && sea.holds(c))
        .filter(|&c| guns.iter().all(|&(g, keep)| afar(c, g, keep)))
        .min_by_key(|&c| (c.d(from), c))
}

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
        let guns: Vec<(Cell, i32)> = t
            .intel
            .targets
            .iter()
            .filter(|e| careful && e.enemy && e.danger > 0 && !e.stats.air && !e.stats.naval)
            .map(|e| {
                let reach = e.stats.primary.range / SCALE;
                (e.center(), berth(e.stats.building, reach))
            })
            .collect();
        let n = decks.len() as i32;
        let sum = decks
            .iter()
            .fold((0, 0), |a, x| (a.0 + x.1.pos.0, a.1 + x.1.pos.1));
        let middle = Cell(sum.0 / n, sum.1 / n);
        let now = t.w.frame;
        let stands = |p: Cell| {
            let mut houses = t.intel.targets.iter();
            houses.any(|e| e.enemy && e.stats.building && e.center() == p)
        };
        let safe = |c: Cell| guns.iter().all(|&(g, keep)| afar(c, g, keep));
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
            houses.sort_unstable();
            let next = houses
                .iter()
                .take(TRIES)
                .find_map(|&(_, p)| Some((p, stand(sea, p, &guns, middle)?)));
            self.mark = next.map(|x| x.0);
            self.stand = next.map(|x| (now, x.1));
        }
        let (Some(mark), Some((_, place))) = (self.mark, self.stand) else {
            return false;
        };
        let house = t
            .intel
            .targets
            .iter()
            .find(|e| e.enemy && e.stats.building && e.center() == mark);
        for &(id, u) in decks {
            tasks.occupied.insert(id);
            let hit = house.and_then(|e| {
                t.w.actions(u)
                    .find(|a| text(a, "kind") == "attack" && text(a, "target") == e.object.id)
                    .filter(|_| !afar(u.pos, mark, DECK))
            });
            match hit {
                Some(a) if safe(u.pos) => {
                    tasks.events.push("deck_strike");
                    out.push((216, Intent::Offered(a)));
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

    #[test]
    fn a_tower_keeps_a_deck_away_less_than_a_tank() {
        assert_eq!(berth(true, 7), 10);
        assert!(berth(true, 5) < berth(false, 5));
        assert!(berth(false, 18) < DECK, "some water must be left");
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
}
