//! Select responders to one incident. Indices refer only to the supplied
//! eligible slice, in stable order for tie breaking.
use std::collections::BTreeMap;

pub type Select = fn(Alarm, &[Responder]) -> Vec<usize>;

#[derive(Clone, Copy, Debug, Default)]
pub struct Alarm {
    pub enemies: usize,
    pub strength: i32,
    pub hurt: bool,
    pub current: bool,
    pub mobilize: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Responder {
    pub team: Option<u32>,
    pub strength: i32,
    pub retained: bool,
    pub distance: i32,
    /// Frames to first useful contact, or i32::MAX without a visible target.
    pub eta: i32,
    pub firepower: i32,
}

impl Alarm {
    /// A local alarm cannot drain the whole field army.
    pub fn limit(self, available: usize) -> usize {
        if self.mobilize {
            available
        } else if self.enemies <= 1 && !self.hurt {
            available.min(3)
        } else {
            available.min((self.enemies.min(10) * 2 + 5).min(24))
        }
    }
}

fn cost(r: Responder) -> i64 {
    i64::from(r.eta.min(240)) + i64::from(r.distance) * 3
        - i64::from(r.firepower) / 10
        - 80 * i64::from(r.retained)
}

/// Keep coherent groups together, then use individual reinforcements.
pub fn select(alarm: Alarm, pool: &[Responder]) -> Vec<usize> {
    if alarm.mobilize || pool.len() < 2 {
        return (0..pool.len()).collect();
    }
    let minimum = if alarm.enemies >= 3 {
        alarm.enemies.saturating_add(3).min(12)
    } else if alarm.hurt || alarm.enemies == 2 {
        4
    } else {
        2
    };
    let limit = alarm.limit(pool.len());
    let mut teams = BTreeMap::<_, Vec<_>>::new();
    for (i, r) in pool.iter().enumerate() {
        teams
            .entry((r.team, r.team.is_none().then_some(i)))
            .or_default()
            .push(i);
    }
    // An active local detail already fights together. Compare its members
    // with fresh teams on cost, but still release them individually when
    // the threat shrinks. A lone straggler keeps the usual solo rank.
    let present = |r: Responder| r.retained && r.eta != i32::MAX;
    let detail = alarm.current
        && alarm.enemies > 0
        && teams.len() < pool.len()
        && pool.iter().filter(|&&r| present(r)).take(2).count() == 2;
    let mut groups = teams
        .into_values()
        .map(|members| {
            let mean = members.iter().map(|&i| cost(pool[i])).sum::<i64>() / members.len() as i64;
            let solo = members.len() == 1 && !(detail && present(pool[members[0]]));
            ((solo, mean, members[0]), members)
        })
        .collect::<Vec<_>>();
    groups.sort_unstable_by_key(|g| g.0);
    let mut chosen = Vec::with_capacity(limit);
    let mut power = 0_i64;
    for (_, group) in groups {
        if chosen.len() == limit
            || (alarm.current
                && chosen.len() >= minimum
                && power >= i64::from(alarm.strength) * 13 / 10)
        {
            break;
        }
        for i in group.into_iter().take(limit - chosen.len()) {
            power += i64::from(pool[i].strength);
            chosen.push(i);
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attack() -> Alarm {
        Alarm {
            current: true,
            enemies: 1,
            strength: 100,
            ..Alarm::default()
        }
    }

    #[test]
    fn keep_intact_team_then_fill_strength_gap_without_exceeding_limit() {
        let solo = Responder {
            strength: 65,
            ..Responder::default()
        };
        let team = Responder {
            team: Some(1),
            eta: 200,
            ..solo
        };
        let pool = [solo, team, team, solo];
        let mut alarm = attack();
        assert_eq!(select(alarm, &pool), [1, 2]);
        alarm.strength = 101;
        assert_eq!(select(alarm, &pool), [1, 2, 0]);
        alarm.strength = i32::MAX;
        assert_eq!(select(alarm, &pool), [1, 2, 0]);
        assert_eq!(select(alarm, &[team; 5]), [0, 1, 2]);
    }

    #[test]
    fn retained_then_strongest_then_stable_index() {
        let solo = Responder {
            strength: 200,
            ..Responder::default()
        };
        let retained = Responder {
            retained: true,
            eta: 70,
            ..solo
        };
        let strong = Responder {
            distance: 3,
            firepower: 100,
            ..solo
        };
        assert_eq!(select(attack(), &[solo, strong, retained, strong]), [2, 1]);
        assert_eq!(select(attack(), &[solo; 4]), [0, 1]);
    }

    #[test]
    fn a_local_detail_competes_on_arrival_and_releases_surplus_members() {
        let alarm = Alarm {
            enemies: 2,
            strength: 200,
            ..attack()
        };
        let relief = Responder {
            team: Some(5),
            strength: 100,
            distance: 4,
            firepower: 100,
            ..Responder::default()
        };
        let here = Responder {
            team: None,
            retained: true,
            ..relief
        };
        let mut pool = [relief; 8];
        pool[4..].fill(here);
        // Four identical tanks suffice. The four already responding should
        // not lose to the other half of their home team on every new view.
        assert_eq!(select(alarm, &pool), [4, 5, 6, 7]);
        assert_eq!(select(attack(), &pool), [4, 5]);
        for (case, eta) in [("slow", 160), ("lost contact", i32::MAX)] {
            pool[4..].fill(Responder { eta, ..here });
            assert_eq!(select(alarm, &pool), [0, 1, 2, 3], "{case}");
        }
        pool[4..].fill(here);
        let stale = Alarm {
            current: false,
            ..alarm
        };
        assert_eq!(select(stale, &pool)[..4], [0, 1, 2, 3]);
        assert_eq!(select(alarm, &pool[..5]), [0, 1, 2, 3]);
        assert_eq!(select(alarm, &pool), [4, 5, 6, 7]);
    }

    #[test]
    fn empty_stale_mobilized_and_recovered() {
        let pool = [Responder {
            strength: 500,
            ..Responder::default()
        }; 25];
        let alarm = attack();
        assert!(select(alarm, &[]).is_empty());
        for (case, request, count) in [
            (
                "stale",
                Alarm {
                    current: false,
                    ..alarm
                },
                3,
            ),
            (
                "damaged",
                Alarm {
                    hurt: true,
                    ..alarm
                },
                4,
            ),
            (
                "large",
                Alarm {
                    enemies: usize::MAX,
                    strength: i32::MAX,
                    ..alarm
                },
                24,
            ),
            (
                "rush",
                Alarm {
                    mobilize: true,
                    ..alarm
                },
                25,
            ),
            ("recovered", alarm, 2),
        ] {
            assert_eq!(
                select(request, &pool),
                (0..count).collect::<Vec<_>>(),
                "{case}"
            );
        }
    }
}
