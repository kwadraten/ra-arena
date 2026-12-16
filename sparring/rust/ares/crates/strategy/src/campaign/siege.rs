//! Compute the smallest formation meeting the assault constraints. All
//! strengths are effective replacement credits, time is engine frames.
//! The force required to reduce a base depends on its defenders AND on how
//! long the surviving factories have to deliver replacements.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stronghold {
    pub reference: i32,
    pub fixed: i32,
    pub mobile: i32,
    pub hidden: i32,
    pub output900: i32,
    /// Sum of one representative vehicle's demolition times.
    pub work: i32,
    pub travel: i32,
    /// Earliest travel time from any known defending producer, in frames.
    pub delivery: i32,
    pub known: bool,
    pub prior_failures: usize,
    pub retry_min: usize,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requirement {
    pub units: usize,
    pub cost: i32,
    pub reinforcements: i32,
    pub siege: i32,
    pub added: i32,
    pub sufficient: bool,
}
impl Stronghold {
    pub fn require(self) -> Option<Requirement> {
        self.with_caution(100)
    }
    /// Scale only the discretionary reserve. Defence, predicted deliveries
    /// and the minimum wave after a failed attack retain their full weight.
    pub fn with_caution(self, percent: i32) -> Option<Requirement> {
        if !(0..=200).contains(&percent) {
            return None;
        }
        let unit = i64::from(self.reference);
        if !(100..=50000).contains(&unit)
            || [
                self.fixed,
                self.mobile,
                self.hidden,
                self.output900,
                self.work,
                self.travel,
                self.delivery,
            ]
            .into_iter()
            .any(|x| !(0..=1_000_000).contains(&x))
        {
            return None;
        }
        // Do not assume unknown capital defenses are zero. A tested loss
        // raises both a percentage reserve and the minimum actual next wave.
        let minimum = if self.known { 2 } else { 4 };
        let floor = minimum.max(self.retry_min.min(129));
        let prior = 10 * self.prior_failures.min(5) as i64;
        let risk = 100 + (15 * i64::from(percent) + 50) / 100 + prior;
        let base = i64::from(self.fixed) + i64::from(self.mobile) + i64::from(self.hidden);
        // Solve against actual replacement credits. Rounding several damaged
        // vehicles to a whole chassis before the test can strand a cohesive
        // force just below a gate even though its sustained output suffices.
        let evaluate = |power: i64| {
            let siege = (i64::from(self.work) * unit + power - 1) / power;
            // Producers are targets too. Full transit but only the first part
            // of reduction can reasonably enjoy all starting factories.
            let exposure = i64::from(self.travel.min(720)) + siege.min(960) / 2;
            let productive = (exposure - i64::from(self.delivery)).max(0);
            let relief = i64::from(self.output900) * productive * 3 / 5 / 900;
            let garrison = base + relief;
            let margin = garrison * risk / 100 + unit / 2;
            let price = margin.max(unit * floor as i64);
            (power >= price && siege <= 1152, siege, relief, price)
        };
        let mut lo = unit * minimum as i64;
        let mut hi = unit * 128;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if evaluate(mid).0 {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        let (sufficient, siege, relief, price) = evaluate(lo);
        Some(Requirement {
            units: ((lo + unit - 1) / unit) as usize,
            cost: lo.max(price) as i32,
            siege: siege as i32,
            reinforcements: relief as i32,
            added: (prior * (base + relief) / 100) as i32,
            sufficient,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn learned_caution_cannot_override_retry_floor_or_create_phantom_failures() {
        let target = Stronghold {
            reference: 900,
            known: true,
            fixed: 7600,
            mobile: 3100,
            hidden: 90,
            ..Default::default()
        };
        let base = target.require().unwrap();
        let low = target.with_caution(0).unwrap();
        let high = target.with_caution(200).unwrap();
        assert_eq!(target.with_caution(100), Some(base.clone()));
        assert!(low.units < base.units && base.units < high.units);
        assert_eq!((low.added, high.added), (0, 0));
        assert!(target.with_caution(201).is_none() && target.with_caution(-1).is_none());
        let retry = Stronghold {
            prior_failures: 1,
            retry_min: 19,
            ..target
        };
        let r = retry.with_caution(0).unwrap();
        assert!(r.units >= 19 && r.added > 0);
    }

    #[test]
    fn minimum_covers_guard_and_elapsed_factory_output() {
        let sample = Stronghold {
            reference: 900,
            known: true,
            mobile: 2000,
            fixed: 1000,
            hidden: 600,
            output900: 3000,
            work: 4500,
            travel: 300,
            ..Default::default()
        };
        // 6050 credits sustain a 670-frame siege with 1270 relief.
        // floor((3600+1270)*115/100)+450 == 6050. At 6049 the
        // relief estimate cannot be lower, so that force is insufficient.
        let request = sample.require().unwrap();
        assert_eq!(
            (
                request.units,
                request.cost,
                request.siege,
                request.reinforcements
            ),
            (7, 6050, 670, 1270)
        );
        // The same factories beyond a 640-frame route cannot reinforce
        // a short strike. Compare to explicitly disabling production.
        let remote = Stronghold {
            delivery: 2000,
            ..sample
        }
        .require()
        .unwrap();
        let none = Stronghold {
            output900: 0,
            ..sample
        }
        .require()
        .unwrap();
        assert_eq!(remote, none);
        assert!(none.cost < request.cost && none.reinforcements == 0);
        let partial = Stronghold {
            delivery: 200,
            ..sample
        }
        .require()
        .unwrap();
        assert!(partial.cost > none.cost && partial.cost < request.cost);
        assert!(
            Stronghold {
                delivery: -1,
                ..sample
            }
            .require()
            .is_none()
        );
        for richer in [
            Stronghold {
                fixed: 3300,
                ..sample
            },
            Stronghold {
                mobile: 4000,
                ..sample
            },
            Stronghold {
                work: 13000,
                ..sample
            },
            Stronghold {
                output900: 6500,
                ..sample
            },
            Stronghold {
                travel: 720,
                ..sample
            },
            Stronghold {
                hidden: 2300,
                ..sample
            },
        ] {
            assert!(
                richer.require().unwrap().units > request.units,
                "{richer:?}"
            );
        }
    }
    #[test]
    fn previous_rebuff_increases_minimum_and_broken_inputs_close_gate() {
        let base = Stronghold {
            reference: 700,
            known: true,
            ..Default::default()
        };
        assert_eq!(base.require().unwrap().units, 2);
        assert_eq!(
            Stronghold {
                known: false,
                ..base
            }
            .require()
            .unwrap()
            .units,
            4
        );
        assert_eq!(
            Stronghold {
                retry_min: 8,
                prior_failures: 1,
                ..base
            }
            .require()
            .unwrap()
            .units,
            8
        );
        assert!(
            !Stronghold {
                retry_min: usize::MAX,
                ..base
            }
            .require()
            .unwrap()
            .sufficient
        );
        assert!(
            !Stronghold {
                work: 1_000_000,
                ..base
            }
            .require()
            .unwrap()
            .sufficient
        );
        assert!(Stronghold { fixed: -1, ..base }.require().is_none());
        assert!(
            Stronghold {
                reference: 0,
                ..base
            }
            .require()
            .is_none()
        );
    }
}
