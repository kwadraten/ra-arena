//! What a rival may own while nobody looks at him.
//!
//! An estimate is built from contacts, and a tank that drove out of sight is
//! forgotten after 480 frames. With the last contact the whole rival used to
//! vanish, and so did the income of all the time in which he was unseen. A
//! house met one heavy tank at 6,144, knew of no rival at all from 8,192 to
//! 11,000, trained two tanks, and met seven of his. Here every living rival
//! keeps a posterior from the first frame on, whether he was met or not.
use super::*;
use buro_strategy::belief::{BeliefConfig, BeliefFilter, Observation, SCALE_BPS};

/// From this frame on a country that lives by its tanks has some. The first
/// heavy tank of a Soviet house was met between 5,900 and 6,400.
const TRACKS: u32 = 7_000;

/// Frames of production that a rival can hold back. After that he has used it.
const HOARD: u32 = 9_000;

/// The settings of the filters here. The answer to tanks takes minutes, so it
/// has to know of those that wait at home.
pub(super) fn config(knobs: &crate::options::Overrides) -> BeliefConfig {
    let config = belief_config(knobs);
    if !knobs.on("long-stock") {
        return config;
    }
    BeliefConfig {
        hoard_frames: HOARD,
        ..config
    }
}

/// The posterior of one rival, as far as other modules need it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Doubt {
    /// Expected value of the army that is not in sight.
    pub hidden: i64,
    /// Soldiers that he is known to own.
    pub crowd: usize,
    /// He owns a war factory or tanks, or his country is expected to.
    pub armored: bool,
    /// Value of the tanks that were seen and not seen to die. The memory of
    /// them fades like that of a crowd.
    pub fleet: i64,
    /// Airships that were seen and not seen to fall. A contact in the air is
    /// forgotten after 144 frames, and they are on the way for thousands.
    pub ships: usize,
    /// Ships that shell the shore with missiles or planes, remembered the same
    /// way. They fire from twenty-five cells and leave sight after each volley.
    pub sieges: usize,
}

/// What was lost in sight during this step.
#[derive(Default)]
pub(super) struct Losses {
    pub value: BTreeMap<String, i64>,
    /// Tanks among them, by owner.
    pub tanks: BTreeMap<String, usize>,
    /// Airships among them, by owner.
    pub ships: BTreeMap<String, usize>,
    /// Siege ships among them, by owner.
    pub sieges: BTreeMap<String, usize>,
}

#[derive(Default)]
pub(super) struct Doubts {
    filters: BTreeMap<String, BeliefFilter>,
    /// Rivals of whom a tank or a war factory was seen at any time.
    tracks: BTreeSet<String>,
    /// Tanks of each rival, and the price of one.
    fleets: BTreeMap<String, (crate::headcount::Headcount, i64)>,
    ships: BTreeMap<String, crate::headcount::Headcount>,
    sieges: BTreeMap<String, crate::headcount::Headcount>,
}

/// Whether tanks are to be expected from somebody who showed none.
fn expected(seen: bool, soviet: bool, now: u32) -> bool {
    seen || soviet && now >= TRACKS
}

fn track(c: &Contact, b: &Book) -> bool {
    c.fixed && b.get(&c.code, &c.category, 0, None).factory == "vehicle" || tank(c, b)
}

pub(super) fn ship(c: &Contact, b: &Book) -> bool {
    !c.fixed && crate::economy::flak::airship(&b.get(&c.code, &c.category, 0, None))
}

/// Only a surface launcher can be counted sunk when it disappears in
/// clear view. A missile submarine may simply have dived.
pub(super) fn siege(c: &Contact) -> bool {
    !c.fixed && crate::airsea::BESIEGERS.contains(&c.code.as_str())
}

/// Whether something that such a ship has launched is in the air. It is seen
/// over the own shore, long before anybody sees the ship.
fn volley(w: &World, b: &Book, owner: &str) -> bool {
    let payloads = [
        b.child_type("CARRIER").unwrap_or("HORNET"),
        b.child_type("DRED").unwrap_or("DMISL"),
        b.child_type("BSUB").unwrap_or("CMISL"),
    ];
    list(w.view, "enemies").iter().any(|e| {
        text(e, "owner") == owner
            && num(e, "health") != Some(0)
            && payloads.contains(&text(e, "type"))
    })
}

pub(crate) fn tank(c: &Contact, b: &Book) -> bool {
    let s = b.get(&c.code, &c.category, 0, None);
    !c.fixed
        && c.category == "vehicle"
        && !s.naval
        && !s.air
        && s.price >= 600
        && s.primary.base > 0
        && !b.has_role(&c.code, Role::Miner)
}

/// One harvester in sight does not make a rival poorer than none.
fn at_least(seen: i64, usual: i64) -> i64 {
    if seen > usual { seen } else { 0 }
}

impl Doubts {
    pub(super) fn update(
        &mut self,
        w: &World,
        g: &Geography,
        k: &Knowledge,
        b: &Book,
        lost: &Losses,
        config: BeliefConfig,
    ) -> BTreeMap<String, Doubt> {
        for c in k.contacts.iter().filter(|c| track(c, b)) {
            if !self.tracks.contains(&c.owner) {
                self.tracks.insert(c.owner.clone());
            }
        }
        let mut result = BTreeMap::new();
        for p in list(w.view, "players") {
            let name = text(p, "name");
            if p["own"] != false
                || p["defeated"] == true
                || name.is_empty()
                || ally_owners(w.view).any(|a| a == name)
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
                raw_income900: at_least(e.income900, config.default_income900),
                raw_production900: at_least(e.production900, config.default_production_late900),
                destroyed_value_delta: lost.value.get(name).copied().unwrap_or(0),
                hidden_building_value: 0,
                scout_coverage_bps: if looked { SCALE_BPS / 2 } else { 0 },
                base_seen_recently: looked,
                is_computer: computer,
            };
            let filter = (self.filters.entry(name.to_owned()))
                .or_insert_with(|| BeliefFilter::with_config(computer, config));
            let own = |c: &&Contact| c.owner == name && c.seen == w.frame && tank(c, b);
            let (count, price) = self.fleets.entry(name.to_owned()).or_default();
            let mine = || k.contacts.iter().filter(own);
            let near = mine().count();
            if near > 0 {
                let sum = mine().map(|c| i64::from(b.get(&c.code, &c.category, 0, None).price));
                *price = sum.sum::<i64>() / near as i64;
            }
            let gone = lost.tanks.get(name).copied().unwrap_or(0);
            let fleet = count.update(w.frame, near, gone) as i64 * *price;
            let aloft = (k.contacts.iter())
                .filter(|c| c.owner == name && c.seen == w.frame && ship(c, b))
                .count();
            let fallen = lost.ships.get(name).copied().unwrap_or(0);
            let ships = self.ships.entry(name.to_owned()).or_default();
            let ships = ships.update(w.frame, aloft, fallen);
            let afloat = (k.contacts.iter())
                .filter(|c| {
                    c.owner == name
                        && c.seen == w.frame
                        && !c.fixed
                        && c.health > 0
                        && crate::knowledge::SEA_CAPITAL_CODES.contains(&c.code.as_str())
                })
                .count()
                .max(usize::from(volley(w, b, name)));
            let sunk = lost.sieges.get(name).copied().unwrap_or(0);
            let sieges = self.sieges.entry(name.to_owned()).or_default();
            let sieges = sieges.update(w.frame, afloat, sunk);
            let soviet = crate::knowledge::Country::from_house(text(p, "country")).soviet();
            result.insert(
                name.to_owned(),
                Doubt {
                    hidden: filter.update(&obs).expected_hidden_army,
                    crowd: e.crowd,
                    armored: expected(self.tracks.contains(name), soviet, w.frame),
                    fleet,
                    ships,
                    sieges,
                },
            );
        }
        result
    }
}

#[cfg(test)]
mod tests;
