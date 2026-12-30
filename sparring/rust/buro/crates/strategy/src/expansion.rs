//! Go/no-go estimate for a mobile second yard. The campaign owns troop
//! allocation. This layer only counts strength which can arrive in time.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Action {
    #[default]
    Wait,
    Clear,
    Assemble,
    Move,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub surplus: i64, // expected incremental mining receipts net of setup
    pub travel: i32,
    pub price: i32,        // replacement cost of the mobile yard
    pub response: i32,     // hostile value at the destination
    pub existing: i32,     // compatible friends near the destination
    pub accompanying: i32, // compatible friends near the actual departure
    pub excess: i32,       // mobile strength available after operations
    pub danger: bool,
    pub owned: bool,
    pub exposed: bool,
    pub confirmed: bool,
    pub corridor: bool,
    pub urgent: bool,
    pub reserve: bool, // another deployed yard survives
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estimate {
    pub action: Action,
    pub safety: i32,
    pub margin: i64,
    pub risk: i32,
}
pub fn assess(v: Evidence) -> Estimate {
    if v.urgent
        || !v.corridor
        || !v.reserve
        || v.price <= 0
        || v.surplus <= 0
        || !(0..=9600).contains(&v.travel)
        || [v.price, v.response, v.existing, v.accompanying, v.excess]
            .iter()
            .any(|&x| !(0..=1_000_000).contains(&x))
    {
        return Estimate::default();
    }
    let exposure = if v.owned && v.confirmed {
        0
    } else if v.exposed || !v.confirmed {
        700
    } else {
        350
    };
    let threat = v.response * 5 / 4;
    let desired = threat
        .saturating_add(exposure)
        .max(if v.travel > 1200 && !v.owned { 950 } else { 0 });
    // Count a unit once even when the two circles overlap. Excess includes
    // the local screen and the column, not unrelated troops on other fronts.
    let credible = (v.existing + v.accompanying).min(v.excess);
    let uncovered = (desired - credible).max(0);
    let odds = (25
        + if v.exposed { 55 } else { 0 }
        + if v.confirmed { 0 } else { 70 }
        + v.travel / 24
        + 220 * uncovered / desired.max(1))
    .min(750);
    let risk = (i64::from(v.price) * i64::from(odds) / 1000) as i32;
    let margin = v.surplus.saturating_sub(i64::from(risk + v.travel / 3));
    let action = if margin <= 0 {
        Action::Wait
    } else if v.danger || v.response > 0 && v.existing < threat {
        Action::Clear
    } else if credible < desired {
        Action::Assemble
    } else {
        Action::Move
    };
    Estimate {
        action,
        safety: desired,
        margin,
        risk,
    }
}
/// Positive values only. A position near safe supply, valuable deposits, or
/// a cleared sector generally warrants deploying before a distant richer spot.
pub fn value(
    gain: i64,
    distance: i32,
    risk: i32,
    priority: bool,
    confirmed: bool,
    spare: bool,
) -> i64 {
    if gain <= 0 || !(0..=512).contains(&distance) || risk < 0 {
        return 0;
    }
    let delay = 100 + i64::from(distance) * 3;
    let return_value = gain.saturating_mul(100) / delay;
    let supported = if priority { return_value / 3 } else { 0 };
    let uncertainty = if confirmed { 0 } else { return_value / 5 };
    let reuse = if spare { (gain / 8).min(800) } else { 0 };
    (return_value + supported + reuse - uncertainty - i64::from(risk) / 3).max(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn viable() -> Evidence {
        Evidence {
            price: 3000,
            surplus: 4800,
            travel: 1700,
            accompanying: 1700,
            excess: 1800,
            confirmed: true,
            corridor: true,
            reserve: true,
            ..Default::default()
        }
    }
    #[test]
    fn saved_strength_releases_expedition_but_not_a_double_booking() {
        let mut v = viable();
        assert_eq!(assess(v).action, Action::Move);
        v.excess = 800;
        assert_eq!(assess(v).action, Action::Assemble);
        v.excess = 5000;
        v.accompanying = 0;
        assert_eq!(assess(v).action, Action::Assemble);
        v.existing = 1800;
        assert_eq!(assess(v).action, Action::Move);
        v.response = 1800;
        assert_eq!(assess(v).action, Action::Clear);
        v.response = 0;
        assert_eq!(assess(v).action, Action::Move);
    }
    #[test]
    fn cleared_ground_needs_a_surviving_base_and_a_route() {
        for v in [
            Evidence {
                urgent: true,
                ..viable()
            },
            Evidence {
                reserve: false,
                ..viable()
            },
            Evidence {
                corridor: false,
                ..viable()
            },
            Evidence {
                surplus: 100,
                ..viable()
            },
            Evidence {
                response: i32::MAX,
                ..viable()
            },
        ] {
            assert_eq!(assess(v).action, Action::Wait, "{v:?}");
        }
        let v = Evidence {
            accompanying: 0,
            owned: true,
            ..viable()
        };
        assert_eq!(assess(v).action, Action::Move);
        assert_eq!(assess(Evidence { danger: true, ..v }).action, Action::Clear);
    }
    #[test]
    fn control_and_route_can_outweigh_raw_richness() {
        let local = value(3000, 16, 50, true, true, true);
        let rich = value(4600, 53, 800, false, false, true);
        assert!(local > rich);
        assert!(value(4600, 16, 50, true, true, true) > local);
        assert_eq!(value(-1, 16, 0, true, true, true), 0);
    }
}
