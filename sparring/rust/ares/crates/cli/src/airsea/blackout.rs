//! Prism towers and Tesla coils are dead metal without electricity. A base
//! that lives behind them is taken through its power plants: the last plant
//! that keeps the lights on is worth as much as all the guns it feeds.
use crate::{combat::Turn, rules::Kind, world::Cell};

/// Confidence in a house that nobody sees at the moment.
const TRUST: i32 = 30;
/// Credits of guns that make the trouble worth it.
const LEAST: i64 = 2_000;
/// More plants than this are rebuilt faster than they fall.
const MOST: i64 = 4;

/// What one plant is worth if so many credits of guns go dark together with
/// the last one that is needed.
fn share(guns: i64, output: i64, drain: i64, plant: i64) -> i64 {
    if guns < LEAST || plant <= 0 || output <= 0 {
        return 0;
    }
    // Nobody has seen every house, so an even balance counts as dark.
    let need = ((output - drain).max(0) + plant - 1) / plant;
    if need > MOST { 0 } else { guns / need.max(1) }
}

/// Credits of remembered guns of this owner that need electricity.
pub(super) fn guns(t: &Turn, owner: Option<&str>) -> i64 {
    houses(t, owner)
        .filter(|(code, _)| t.book.facts(code).is_powered_defense)
        .map(|(_, s)| i64::from(s.price.max(0)))
        .sum()
}

fn houses<'a>(
    t: &'a Turn,
    owner: Option<&'a str>,
) -> impl Iterator<Item = (&'a str, crate::rules::Stats)> + 'a {
    (t.intel.knowledge.contacts.iter())
        .filter(move |c| c.fixed && c.quality >= TRUST && owner.is_none_or(|o| c.owner == o))
        .map(|c| (c.code.as_str(), t.book.get(&c.code, &c.category, 0, None)))
}

/// Credits of guns that this house keeps alive.
pub(super) fn prize(t: &Turn, code: &str, at: Cell) -> i64 {
    if !t.policy.knobs.on("blackout") || t.book.kind(code) != Kind::Power {
        return 0;
    }
    let Some(owner) = (t.intel.knowledge.contacts.iter())
        .find(|c| c.fixed && c.cell == at)
        .map(|c| c.owner.as_str())
    else {
        return 0;
    };
    let (mut output, mut drain) = (0, 0);
    for (_, s) in houses(t, Some(owner)) {
        let p = i64::from(s.power);
        output += p.max(0);
        drain += (-p).max(0);
    }
    let plant = i64::from(t.book.get(code, "building", 0, None).power);
    share(guns(t, Some(owner)), output, drain, plant)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plant_that_keeps_the_lights_on_is_worth_its_guns() {
        assert_eq!(share(9_000, 1_000, 950, 200), 9_000, "one is enough");
        assert_eq!(share(9_000, 1_400, 950, 200), 3_000, "three of them");
        assert_eq!(
            share(9_000, 800, 950, 200),
            9_000,
            "dark already, so keep it"
        );
    }

    #[test]
    fn a_full_grid_or_a_few_guns_are_left_alone() {
        assert_eq!(share(1_500, 1_000, 950, 200), 0, "a single tower");
        assert_eq!(share(9_000, 3_000, 950, 200), 0, "eleven plants");
        assert_eq!(share(9_000, 0, 950, 200), 0);
        assert_eq!(share(9_000, 1_000, 950, 0), 0);
    }
}
