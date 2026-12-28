//! How many guns against aircraft the base needs.
//!
//! A spy plane carries a camera as its weapon. It crossed the base in every
//! one of sixteen games, counted as an air force each time, and the house
//! paid a thousand credits for missiles while nine heavy tanks were coming.
use super::*;
use crate::rules::Stats;

/// One site answers aircraft worth this much.
const SHARE: i64 = 2_000;
const MOST: usize = 3;

/// An aircraft that shoots, or lands somebody who does. `strict` asks whether
/// its weapon can hurt anything at all.
pub(crate) fn raider(s: &Stats, strict: bool) -> bool {
    let armed = if strict {
        s.primary.harms() || s.secondary.harms()
    } else {
        s.primary.base > 0
    };
    (s.air || s.aircraft) && (armed || s.seats > 0)
}

pub(crate) fn strict(t: &Turn) -> bool {
    t.policy.knobs.on("camera-plane")
}

/// Sites for a known air force, whatever stands already.
fn sites(value: i64) -> usize {
    (((value + SHARE - 1) / SHARE).max(1) as usize).min(MOST)
}

/// The number of sites that the base should have now.
pub(super) fn wanted(t: &Turn) -> usize {
    let known = t.intel.knowledge.contacts.iter().filter_map(|c| {
        let s = t.book.get(&c.code, &c.category, 0, None);
        (!c.fixed && raider(&s, true) && !crate::knowledge::transient(&c.code))
            .then_some(i64::from(s.price))
    });
    sites(known.sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_is_no_reason_for_missiles() {
        let book = crate::rules::tests::compile(
            "[AircraftTypes]\n1=SPYP\n2=ORCA\n3=SHAD\n[InfantryTypes]\n1=JUMPJET\n[VehicleTypes]\n1=HTNK\n\
             [SPYP]\nStrength=150\nPrimary=Camera\n[ORCA]\nStrength=150\nCost=1200\nPrimary=Bomb\n\
             [SHAD]\nStrength=175\nCost=1100\nPassengers=5\n\
             [JUMPJET]\nStrength=125\nCost=600\nPrimary=Bomb\nJumpJet=yes\nConsideredAircraft=yes\n\
             [HTNK]\nStrength=400\nCost=900\nPrimary=Bomb\n\
             [Camera]\nDamage=6\nRange=20\nWarhead=Dummy\n[Dummy]\nVerses=0%,0%,0%,0%,0%,0%,0%,0%,0%,0%,0%\n\
             [Bomb]\nDamage=50\nRange=6\nROF=60\nWarhead=HE\n[HE]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n",
        );
        let plane = |code: &str| book.get(code, "aircraft", 0, None);
        assert!(!raider(&plane("SPYP"), true));
        assert!(raider(&plane("SPYP"), false), "as it used to be");
        assert!(raider(&plane("ORCA"), true));
        assert!(!raider(&book.get("HTNK", "vehicle", 0, None), true));
    }

    #[test]
    fn a_site_for_every_few_planes() {
        assert_eq!((sites(0), sites(1_200), sites(2_000)), (1, 1, 1));
        assert_eq!((sites(3_600), sites(12_000)), (2, 3));
    }
}
