//! Receding-horizon allocation of a finite ground reserve. Each branch
//! chooses at most one new district and keeps a separate escort and home
//! reserve. Stage two can reinforce, rotate, or launch the main effort.
use std::cmp::Reverse;
#[derive(Debug, Clone, Copy, Default)]
pub struct District {
    pub resource: i32,
    pub asset: i32,
    pub approach: i32,
    pub hazard: i32,
    pub distance: i32,
    pub accessible: bool,
    pub guarded: bool,
    pub adjacent: bool,
    pub gate: bool,
    pub current: bool,
    pub escort: bool,
    pub urgent: bool,
    pub exposed: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Merit {
    pub index: usize,
    pub value: i32,
    pub need: usize,
    pub risk: i32,
    pub cost: i32,
}
impl District {
    pub fn rank(self, index: usize, unit: i32) -> Option<Merit> {
        if !self.accessible
            || self.exposed
            || self.guarded && !self.urgent && !self.escort
            || !(100..=50000).contains(&unit)
            || [
                self.resource,
                self.asset,
                self.approach,
                self.hazard,
                self.distance,
            ]
            .into_iter()
            .any(|x| !(0..=1_000_000).contains(&x))
        {
            return None;
        }
        let risk = self.hazard.max(self.approach);
        // A diminishing return curbs long detours to a single huge deposit.
        let stock = self.resource.min(10_000) / 3 + (self.resource - 10_000).clamp(0, 40_000) / 14;
        let value = stock
            + self.asset.min(8000)
            + i32::from(self.adjacent) * 650
            + i32::from(self.gate) * 350
            + i32::from(self.urgent) * 950
            + i32::from(self.escort) * 1600;
        if value == 0 {
            return None;
        }
        let exposure = (risk * 5 / 4 + unit - 1) / unit;
        let need = (1 + exposure)
            .max(i32::from(self.distance > 15) + 1)
            .max(if self.urgent { 2 } else { 1 }) as usize;
        // Breakthroughs belong to the main effort, not a harassment task.
        if need > 6 {
            return None;
        }
        let cost = self.distance.min(400) * 32 + risk * 2 / 3;
        let merit = value - cost + i32::from(self.current) * 1150;
        (merit > 0).then_some(Merit {
            index,
            value: merit,
            need,
            risk,
            cost,
        })
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Resources {
    pub force: usize,
    pub reference: i32,
    pub required: usize,
    pub guard: usize,
    pub escort: usize,
    /// A future mine can wait one planning stage for its first escort.
    /// Actual mobile yards, current escorts and threatened sites never qualify.
    pub prospective: bool,
    pub recruits: usize,
    pub target: i32,
    pub permit: bool,
    pub fighting: bool,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub home: usize,
    pub escort: usize,
    pub capture: usize,
    pub primary: usize,
    pub sector: Option<usize>,
    pub assault: bool,
}
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Distribution {
    pub now: Split,
    pub later: Split,
    pub score: i32,
    pub nodes: usize,
    pub escort_option: bool,
    pub ranked: Vec<Merit>,
}

pub type Allocator = fn(Resources, &[District]) -> Option<Distribution>;

impl Resources {
    /// Solver limit for a single column, independent of the total field force.
    pub const MAX_REQUIRED: usize = 128;

    fn valid(self, districts: &[District]) -> bool {
        (100..=50000).contains(&self.reference)
            && self.force <= 512
            && (1..=Self::MAX_REQUIRED).contains(&self.required)
            && self.guard <= 32
            && self.escort <= 16
            && self.recruits <= 32
            && (0..=1_000_000).contains(&self.target)
            && districts.len() <= 256
    }

    fn can_delay_escort(self) -> bool {
        self.prospective
            && self.fighting
            && self.permit
            && self.escort == 1
            && self.guard.checked_add(self.required) == Some(self.force)
    }

    /// Enforce actual commitments at the boundary, independent of how a
    /// solver scores its options. The projection never receives orders.
    pub fn assign(self, solver: Allocator, districts: &[District]) -> Option<Distribution> {
        if !self.valid(districts) {
            return None;
        }
        let mut report = solver(self, districts)?;
        let x = report.now;
        let home = self.guard.min(self.force);
        let escort = self.escort.min(self.force - home);
        let deferred = self.can_delay_escort() && x.assault && x.escort == 0;
        let free = self.force.checked_sub(x.home)?.checked_sub(x.escort)?;
        if x.home < home
            || (x.escort < escort && !deferred)
            || free.checked_sub(x.capture)? != x.primary
            || x.assault && (!self.permit || x.primary < self.required)
        {
            return None;
        }
        match x.sector {
            None if x.capture != 0 => return None,
            Some(i) => {
                let d = districts.get(i)?;
                if !d.accessible || d.exposed || x.capture == 0 && !(d.escort && x.escort > 0) {
                    return None;
                }
            }
            _ => {}
        }
        report.escort_option = self.can_delay_escort();
        Some(report)
    }
}

const MAX_SITES: usize = 16;
fn options(
    force: usize,
    s: &Resources,
    candidates: &[Merit],
    districts: &[District],
    secured: Option<usize>,
    pushing: bool,
    mut accept: impl FnMut(Split, i32, usize),
) {
    let home = force.min(s.guard);
    // A live escort commitment cannot be traded away for projected income.
    let escort = s.escort.min(force - home);
    let free = force - home - escort;
    let shortfall = ((s.guard - home) + (s.escort - escort)) as i32;
    for i in 0..=candidates.len() {
        let m = candidates.get(i);
        let mut capture = 0;
        let mut returns = 0;
        let mut wear = 0;
        if let Some(site) = m {
            if Some(site.index) == secured {
                continue;
            }
            let d = districts[site.index];
            let already = if d.escort { escort } else { 0 };
            capture = site.need.saturating_sub(already);
            if capture > free || (!d.escort && !d.urgent && capture > free / 2) {
                continue;
            }
            // A risky detachment can reduce next period's available force.
            wear = if site.risk > 0 {
                (site.risk as usize / s.reference as usize).min(capture)
            } else {
                0
            };
            returns = site.value - capture as i32 * s.reference / 6;
            if returns <= 0 {
                continue;
            }
        }
        let primary = free - capture;
        let assault = s.permit && primary >= s.required;
        let gap = s.required.saturating_sub(primary).min(4) as i32;
        let denied = gap * s.reference / 6;
        let press = if assault {
            s.target.clamp(5500, 12000) + s.reference
        } else if pushing {
            -9000
        } else {
            0
        };
        let score = returns + press - denied - shortfall * 2300;
        let split = Split {
            home,
            escort,
            capture,
            primary,
            sector: m.map(|v| v.index),
            assault,
        };
        accept(split, score, wear)
    }
}

pub fn allocate(s: Resources, districts: &[District]) -> Option<Distribution> {
    if !s.valid(districts) {
        return None;
    }
    let mut ranked: Vec<_> = districts
        .iter()
        .enumerate()
        .filter_map(|(i, d)| d.rank(i, s.reference))
        .collect();
    ranked.sort_by_key(|m| (Reverse(m.value), m.need, m.risk, m.index));
    ranked.truncate(MAX_SITES);
    let mut best = None;
    let mut nodes = 0;
    let mut consider = |now: Split, value: i32, loss: usize| {
        nodes += 1;
        let future = s.force.saturating_sub(loss) + s.recruits;
        options(
            future,
            &s,
            &ranked,
            districts,
            now.sector,
            now.assault,
            |later, next, _| {
                nodes += 1;
                let score = value + next * 2 / 5;
                let key = (
                    score,
                    now.assault,
                    Reverse(now.capture),
                    Reverse(now.sector),
                );
                if best.is_none_or(|(prior, _, _)| key > prior) {
                    best = Some((key, now, later));
                }
            },
        );
    };
    // This branch first keeps an already ordered, fully funded column
    // intact, then charges the escort to the next force budget. Delaying
    // the mine costs a reference unit's worth of tempo. The ordinary
    // branch may still win if immediately securing that site is better.
    let escort_option = s.can_delay_escort();
    if escort_option {
        consider(
            Split {
                home: s.guard,
                primary: s.required,
                assault: true,
                ..Split::default()
            },
            s.target.clamp(5500, 12000),
            0,
        );
    }
    options(s.force, &s, &ranked, districts, None, s.fighting, consider);
    let ((score, ..), now, later) = best?;
    Some(Distribution {
        score,
        now,
        later,
        nodes,
        escort_option,
        ranked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn resources() -> Resources {
        Resources {
            force: 10,
            reference: 900,
            required: 5,
            guard: 1,
            escort: 2,
            prospective: false,
            recruits: 2,
            target: 9800,
            permit: true,
            fighting: false,
        }
    }
    fn ore(d: i32) -> District {
        District {
            resource: 21000,
            distance: d,
            accessible: true,
            ..Default::default()
        }
    }
    #[test]
    fn siege_allows_simultaneous_cover_and_control_without_double_spending() {
        let s = resources();
        let plan = allocate(s, &[ore(21), ore(58)]).unwrap();
        assert_eq!(
            plan.now,
            Split {
                home: 1,
                escort: 2,
                capture: 2,
                primary: 5,
                sector: Some(0),
                assault: true
            }
        );
        assert_eq!(plan.later.sector, Some(1));
        let s = Resources { force: 8, ..s };
        let joined = allocate(
            s,
            &[District {
                escort: true,
                ..ore(21)
            }],
        )
        .unwrap();
        assert_eq!(
            (joined.now.escort, joined.now.capture, joined.now.primary),
            (2, 0, 5)
        );
        assert!(joined.now.assault);
    }
    #[test]
    fn inactive_or_depleted_field_cannot_outrank_reachable_safe_income() {
        let rows = [
            District {
                hazard: 6300,
                ..ore(5)
            },
            District {
                accessible: false,
                ..ore(3)
            },
            District {
                guarded: true,
                ..ore(1)
            },
            District {
                exposed: true,
                ..ore(2)
            },
            District {
                resource: 350,
                ..ore(1)
            },
            ore(20),
            ore(70),
            District {
                approach: 810,
                ..ore(20)
            },
        ];
        let p = allocate(
            Resources {
                force: 7,
                required: 8,
                recruits: 6,
                ..resources()
            },
            &rows,
        )
        .unwrap();
        assert_eq!(p.now.sector, Some(5), "{p:?}");
        assert!(!p.now.assault && p.later.assault);
        assert!(!p.ranked.iter().any(|v| v.index <= 3));
    }
    #[test]
    fn interrupted_formation_refuses_unfunded_waves_and_can_recover() {
        let s = resources();
        for force in 0..=14 {
            let plan = allocate(Resources { force, ..s }, &[ore(21)]).unwrap();
            let a = plan.now;
            assert_eq!(a.primary + a.capture + a.escort + a.home, force);
            assert_eq!(a.assault, force >= 8, "{force} {a:?}");
            if force < 3 {
                assert_eq!(a.capture, 0);
            }
            if force < 7 {
                assert_eq!(a.sector, None);
            }
            assert!(
                !allocate(
                    Resources {
                        force,
                        permit: false,
                        ..s
                    },
                    &[]
                )
                .unwrap()
                .now
                .assault
            );
        }
    }
    #[test]
    fn only_a_future_escort_can_wait_until_the_next_allocation() {
        let s = Resources {
            force: 6,
            guard: 1,
            required: 5,
            escort: 1,
            prospective: true,
            fighting: true,
            recruits: 1,
            ..resources()
        };
        let site = District {
            escort: true,
            ..ore(30)
        };
        let got = allocate(s, &[site]).unwrap();
        assert!(got.escort_option && got.now.assault && got.later.assault);
        assert_eq!((got.now.escort, got.later.escort), (0, 1));
        assert_eq!((got.now.primary, got.later.primary), (5, 5));
        assert_eq!(got.now.home, 1);
        for current in [
            Resources {
                prospective: false,
                ..s
            },
            Resources { force: 5, ..s },
            Resources {
                fighting: false,
                ..s
            },
            Resources { permit: false, ..s },
            Resources { escort: 2, ..s },
            Resources { force: 7, ..s },
        ] {
            let alt = allocate(current, &[site]).unwrap();
            assert!(!alt.escort_option);
            assert_eq!(alt.now.escort, current.escort, "{alt:?}");
            assert_eq!(alt.now.assault, current.force == 7);
        }
        // With no expected delivery the next-stage plan still owes an
        // escort. Never let the same unit fight at two sites.
        let wait = allocate(Resources { recruits: 0, ..s }, &[]).unwrap();
        assert!(wait.now.assault && !wait.later.assault);
        assert_eq!(wait.later.escort, 1);
        assert_eq!(wait.later.primary, 4);
    }
    #[test]
    fn deterministic_bound_with_repeated_values_and_invalid_inputs() {
        let sites = vec![ore(13); 256];
        let p = allocate(resources(), &sites).unwrap();
        assert_eq!(p.now.sector, Some(0));
        assert_eq!(p.ranked.len(), 16);
        assert!(p.nodes <= 17 + 17 * 17);
        assert_eq!(Some(p), allocate(resources(), &sites));
        assert!(allocate(resources(), &vec![ore(7); 257]).is_none());
        for s in [
            Resources {
                force: usize::MAX,
                ..resources()
            },
            Resources {
                reference: 1,
                ..resources()
            },
            Resources {
                required: 0,
                ..resources()
            },
        ] {
            assert!(allocate(s, &[]).is_none(), "{s:?}");
        }
    }

    #[test]
    fn replacement_cannot_spend_other_units_or_bypass_commitments() {
        let resources = resources();
        let good = Split {
            home: 1,
            escort: 2,
            primary: 7,
            assault: true,
            ..Default::default()
        };
        let solver: Allocator = |r, d| {
            let now = Split {
                home: 1,
                escort: 2,
                primary: 7,
                assault: true,
                ..Default::default()
            };
            let now = match d.len() {
                0 => now,
                1 => Split {
                    home: 0,
                    primary: 8,
                    ..now
                },
                2 => Split {
                    escort: 1,
                    primary: 8,
                    ..now
                },
                3 => Split {
                    primary: usize::MAX,
                    ..now
                },
                4 => Split {
                    sector: Some(4),
                    capture: 1,
                    primary: 6,
                    ..now
                },
                5 => Split {
                    sector: Some(0),
                    capture: 1,
                    primary: 6,
                    ..now
                },
                _ => panic!("oversize input reached the solver: {}", r.force),
            };
            Some(Distribution {
                now,
                ..Default::default()
            })
        };
        for count in [1, 2, 3, 4, 5, 257] {
            assert!(
                resources
                    .assign(solver, &vec![District::default(); count])
                    .is_none()
            );
        }
        assert!(
            Resources {
                permit: false,
                ..resources
            }
            .assign(solver, &[])
            .is_none()
        );
        assert_eq!(resources.assign(solver, &[]).unwrap().now, good);
    }
}
