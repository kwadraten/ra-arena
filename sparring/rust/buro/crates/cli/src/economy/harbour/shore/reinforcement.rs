//! A visible group can justify one specialist before the ferry reaches
//! home. A remote sighting only matters beside that player's own lift.
use super::*;
use crate::{
    airsea::landing::{COMMANDOS, CROWD},
    knowledge::MARKSMAN_CODES,
    rules::Stats,
};

pub(super) struct Wave<'a> {
    foot: &'a Stats,
    count: usize,
    // Estimated passage of a nearby lift. No assumption about its cargo.
    passage: Option<i32>,
}

/// A ship that is about to collect a visible group can give us time for
/// one more production cycle. Keep the same range for an unconfirmed
/// course, a turn away, or a boat passing across the line of sight.
fn pickup(ship: Cell, course: Option<Cell>, troops: Cell) -> bool {
    ship.d(troops) <= REACH * REACH
        || course.is_some_and(|next| {
            next.d(troops) <= REACH * REACH
                && crate::campaign::island::closing_on(ship, next, troops)
        })
}

pub(super) fn wave<'a>(t: &'a Turn, near: bool) -> Option<Wave<'a>> {
    if !t.policy.knobs.on("crowd-counter") || t.intel.targets.len() < CROWD {
        return None;
    }
    let ships = t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && e.object.hp != Some(0)
                && crate::airsea::TRANSPORT.contains(&e.object.code)
                && e.object.occupants() != Some(0)
                && water(t.map, e.center())
        })
        .take(8)
        .map(|ship| {
            let pos = ship.center();
            let course = crate::campaign::island::ferry_course(t, ship);
            let delay = crate::ballistics::closing(
                point(pos).distance(point(t.w.home)),
                0,
                0,
                ship.stats.speed,
            );
            (text(ship.object.raw, "owner"), pos, course, delay)
        })
        .collect::<Vec<_>>();
    if !near && ships.is_empty() {
        return None;
    }
    let mut waves = std::collections::BTreeMap::new();
    for e in &t.intel.targets {
        if !e.enemy
            || e.object.hp == Some(0)
            || e.object.category != "infantry"
            || e.stats.air
            || e.stats.aircraft
            || !e.stats.body_known
            || !e.stats.armed_on_ground()
            || e.miner
        {
            continue;
        }
        let owner = text(e.object.raw, "owner");
        let on_beach = near && e.center().d(t.w.home) <= REACH * REACH;
        let mut lift = ships
            .iter()
            .copied()
            .filter(|&(house, ship, course, _)| {
                !owner.is_empty() && house == owner && pickup(ship, course, e.center())
            })
            .peekable();
        if !on_beach && lift.peek().is_none() {
            continue;
        }
        // Ignore isolated specialists. A group of the same armor class
        // must itself justify an anti-personnel purchase.
        let line = waves.entry((owner, e.stats.armor)).or_insert(Wave {
            count: 0,
            foot: &e.stats,
            passage: None,
        });
        line.count += 1;
        if line.foot.full < e.stats.full {
            line.foot = &e.stats;
        }
        if !near {
            for delay in lift.filter_map(|(_, _, _, d)| d) {
                line.passage = Some(line.passage.map_or(delay, |d| d.min(delay)));
            }
        }
    }
    waves
        .into_values()
        .filter(|w| w.count >= CROWD)
        .max_by_key(|w| (w.count, w.foot.full))
}

/// A first round can remove at most one soldier. Additional damage to
/// that same target cannot buy an advantage over a faster second shot.
/// C4 is a capability against buildings. Only the selected weapon tells
/// whether this shot at an infantry target consumes its operator.
fn cycle(s: Stats, foot: &Stats) -> Option<i32> {
    let h = s.hit(foot);
    (s.cost_known
        && s.body_known
        && s.price > 0
        && s.speed > 0
        && !s.air
        && !s.naval
        && h.range > 0
        && h.reload > 0
        && !h.suicide
        && foot.full > 0
        && h.damage >= foot.full)
        .then_some(h.reload)
}

impl Wave<'_> {
    /// Cover a second firing position when a focused volley can kill the
    /// first guard before another target can be acquired. The purchase
    /// below still has to fit the remaining passage and the current purse.
    pub(super) fn response(&self, t: &Turn) -> (usize, Option<Watch>) {
        let w = t.w;
        let mut available = 0;
        let mut exposed = false;
        for &u in &w.units {
            if !MARKSMAN_CODES.contains(&u.code)
                || w.loaded(u)
                || u.raw["mission"] == "Enter"
                || !local(t, &u)
            {
                continue;
            }
            let guard = t.book.profile(u);
            if cycle(guard, self.foot).is_none() {
                continue;
            }
            available += 1;
            let hit = self.foot.hit(&guard);
            let health = i64::from(guard.full) * i64::from(u.hp.unwrap_or(100).clamp(1, 100));
            exposed |= hit.range > 0
                && !hit.suicide
                && i64::from(hit.damage) * self.count as i64 * 100 >= health
                && self.foot.cost_known
                && i64::from(self.foot.price) * self.count as i64 > i64::from(guard.price);
            if available >= 2 && exposed {
                break;
            }
        }
        let reserve = 1 + usize::from(exposed);
        let bid = (available < reserve)
            .then(|| counter(t, self, available))
            .flatten();
        (reserve, bid)
    }
}

fn counter(t: &Turn, wave: &Wave, present: usize) -> Option<Watch> {
    let foot = wave.foot;
    let w = t.w;
    let queue = list(w.view, "production");
    let mut exits = w
        .bases
        .iter()
        .filter(|b| t.book.kind(b.code) == Kind::Barracks && !b.can("primary_factory"))
        .peekable();
    if exits.peek().is_none() || !exits.all(|b| local(t, b)) {
        return None;
    }
    let busy = queue.iter().any(|q| q["category"] == "infantry");
    MARKSMAN_CODES
        .iter()
        .copied()
        .filter_map(|code| {
            if COMMANDOS.contains(&code) && !t.policy.knobs.on("sea-commandos") {
                return None;
            }
            let s = t.book.get(code, "infantry", 0, None);
            let interval = cycle(s, foot)?;
            let queued = queue.iter().any(|q| {
                q["category"] == "infantry"
                    && q["type"] == code
                    && matches!(text(q, "state"), "building" | "paused")
            });
            if !queued
                && (busy
                    || w.cash? < s.price
                    || !w.offers.iter().any(|a| {
                        a["kind"] == "produce" && a["category"] == "infantry" && a["type"] == code
                    }))
            {
                return None;
            }
            let train = t.book.duration(s, 1)?;
            if present > 0
                && !queued
                && (wave.passage.is_none_or(|d| d < train)
                    || !foot.cost_known
                    || i64::from(foot.price) * wave.count as i64 <= i64::from(s.price))
            {
                return None;
            }
            let clear = i64::from(train)
                + i64::from(interval) * (wave.count.div_ceil(present + 1) as i64 - 1);
            Some((clear, s.price, code, queued))
        })
        .min()
        .map(|(_, _, code, queued)| Watch {
            code,
            queued,
            massed: true,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_close_or_converging_lift_extends_the_warning() {
        let troops = Cell(40, 50);
        let lift = Cell(51, 36);
        assert!(pickup(lift, Some(Cell(48, 40)), troops));
        assert!(!pickup(lift, None, troops));
        assert!(!pickup(lift, Some(Cell(55, 33)), troops));
        assert!(!pickup(lift, Some(Cell(50, 37)), troops));
        assert!(pickup(Cell(40, 35), None, troops));
        assert!(!pickup(Cell(40, 34), Some(Cell(45, 36)), troops));
    }

    #[test]
    fn a_sapper_can_keep_firing_a_sidearm_but_cannot_repeat_a_suicide_shot() {
        for (suicide, expected) in [("no", Some(12)), ("yes", None)] {
            let b = crate::rules::tests::compile(&format!(
                "[InfantryTypes]\n10=SAPPER\n11=FOOT\n\
                 [SAPPER]\nC4=yes\nPrimary=Sidearm\nCost=850\nSpeed=5\nStrength=110\nArmor=none\n\
                 [FOOT]\nStrength=90\nArmor=flak\n\
                 [Sidearm]\nSuicide={suicide}\nDamage=100\nRange=6\nROF=12\nWarhead=Shot\n\
                 [Shot]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n"
            ));
            let g = b.get("SAPPER", "infantry", 0, None);
            assert!(g.demolition);
            assert_eq!(cycle(g, &b.get("FOOT", "infantry", 0, None)), expected);
        }
    }

    #[test]
    #[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
    fn stock_commando_can_cover_a_rifle_landing() {
        let Some(file) = std::env::var_os("BURO_RULES_INI") else {
            return;
        };
        let book = Book::load(
            &crate::rules::Sources {
                base: Some(file.into()),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        let seal = book.get("GHOST", "infantry", 0, None);
        let foot = book.get("E2", "infantry", 0, None);
        assert!(seal.demolition);
        assert_eq!(cycle(seal, &foot), Some(10));
        assert_eq!(book.duration(seal, 1), Some(594));
    }
}
