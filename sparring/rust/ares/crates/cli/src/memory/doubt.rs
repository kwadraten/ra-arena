//! What a rival may own while nobody looks at him.
//!
//! An estimate is built from contacts, and a tank that drove out of sight is
//! forgotten after 480 frames. With the last contact the whole rival used to
//! vanish, and so did the income of all the time in which he was unseen. A
//! house met one heavy tank at 6,144, knew of no rival at all from 8,192 to
//! 11,000, trained two tanks, and met seven of his. Here every living rival
//! keeps a posterior from the first frame on, whether he was met or not.
use super::*;
use ares_strategy::belief::{BeliefConfig, BeliefFilter, Observation, SCALE_BPS};

/// From this frame on a country that lives by its tanks has some. The first
/// heavy tank of a Soviet house was met between 5,900 and 6,400.
const TRACKS: u32 = 7_000;

/// The posterior of one rival, as far as other modules need it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Doubt {
    /// Expected value of the army that is not in sight.
    pub hidden: i64,
    /// Soldiers that he is known to own.
    pub crowd: usize,
    /// He owns a war factory or tanks, or his country is expected to.
    pub armored: bool,
}

#[derive(Default)]
pub(super) struct Doubts {
    filters: BTreeMap<String, BeliefFilter>,
    /// Rivals of whom a tank or a war factory was seen at any time.
    tracks: BTreeSet<String>,
}

/// Whether tanks are to be expected from somebody who showed none.
fn expected(seen: bool, soviet: bool, now: u32) -> bool {
    seen || soviet && now >= TRACKS
}

fn track(c: &Contact, b: &Book) -> bool {
    let s = b.get(&c.code, &c.category, 0, None);
    if c.fixed {
        s.factory == "vehicle"
    } else {
        c.category == "vehicle"
            && !s.naval
            && !s.air
            && s.price >= 600
            && s.primary.base > 0
            && !b.has_role(&c.code, Role::Miner)
    }
}

impl Doubts {
    pub(super) fn update(
        &mut self,
        w: &World,
        g: &Geography,
        k: &Knowledge,
        b: &Book,
        lost: &BTreeMap<String, i64>,
        config: BeliefConfig,
    ) -> BTreeMap<String, Doubt> {
        for c in k.contacts.iter().filter(|c| track(c, b)) {
            if !self.tracks.contains(&c.owner) {
                self.tracks.insert(c.owner.clone());
            }
        }
        let allies = list(w.view, "allies");
        let mut result = BTreeMap::new();
        for p in list(w.view, "players") {
            let name = text(p, "name");
            if p["own"] != false
                || p["defeated"] == true
                || name.is_empty()
                || allies.iter().any(|a| a == name)
            {
                continue;
            }
            let none = Estimate::default();
            let e = k.enemies.get(name).unwrap_or(&none);
            let looked = e
                .capital
                .or(g.atlas.opposite)
                .is_some_and(|c| g.visible(c) || g.age(c, w.frame).is_some_and(|age| age <= 900));
            let computer = p["human"] == false;
            let obs = Observation {
                frame: w.frame,
                // The filter takes the time since its last update.
                dt: 0,
                observed_buildings: (e.assets - e.field - e.hidden).max(0),
                observed_tech: e.invested_tech,
                observed_field: e.field,
                observed_pressure: e.pressure,
                observed_foot: e.foot,
                observed_factories: e.factories,
                observed_workers: e.workers,
                observed_labs: e.observed_labs,
                observed_air: e.air,
                observed_supers: 0,
                raw_income900: e.income900,
                raw_production900: e.production900,
                destroyed_value_delta: lost.get(name).copied().unwrap_or(0),
                hidden_building_value: 0,
                scout_coverage_bps: if looked { SCALE_BPS / 2 } else { 0 },
                base_seen_recently: looked,
                is_computer: computer,
            };
            let filter = (self.filters.entry(name.to_owned()))
                .or_insert_with(|| BeliefFilter::with_config(computer, config));
            let soviet = crate::economy::soviet(text(p, "country"));
            result.insert(
                name.to_owned(),
                Doubt {
                    hidden: filter.update(&obs).expected_hidden_army,
                    crowd: e.crowd,
                    armored: expected(self.tracks.contains(name), soviet, w.frame),
                },
            );
        }
        result
    }
}

#[cfg(test)]
mod tests;
