//! Preview the *change* in eligibility, without granting a build right.
//! Direct dependencies used by demolition scoring remain distinct from
//! interchangeable prerequisites in an investment forecast.
use super::*;

#[derive(Default)]
pub(super) struct Groups(BTreeMap<String, Vec<String>>);

pub(super) fn codes(s: &Section, k: &str) -> Vec<String> {
    field(s, k)
        .split(',')
        .map(str::trim)
        .filter(|v| {
            !v.is_empty() && !v.eq_ignore_ascii_case("none") && !v.eq_ignore_ascii_case("<none>")
        })
        .take(64)
        .map(str::to_owned)
        .collect()
}

impl Groups {
    pub(super) fn read(g: &Section) -> Self {
        let mut groups = BTreeMap::new();
        for (key, group) in [
            ("Power", "POWER"),
            ("Factory", "FACTORY"),
            ("Barracks", "BARRACKS"),
            ("Radar", "RADAR"),
            ("Tech", "TECH"),
            ("Proc", "PROC"),
        ] {
            let mut members = codes(g, &format!("Prerequisite{key}"));
            if group == "PROC" {
                members.extend(codes(g, "PrerequisiteProcAlternate"));
            }
            if !members.is_empty() {
                groups.insert(group.to_owned(), members);
            }
        }
        Self(groups)
    }
    pub(super) fn is_group(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    pub(super) fn meets(&self, need: &str, code: &str) -> bool {
        need.eq_ignore_ascii_case(code)
            || self
                .0
                .get(need)
                .is_some_and(|v| v.iter().any(|k| k.eq_ignore_ascii_case(code)))
    }
}

#[derive(Clone)]
pub(super) struct Access {
    needed: Vec<String>,
    barred: Vec<String>,
    special: bool,
    pub(super) level: i32,
    pub(super) limit: i32,
    pub(super) alternatives: Vec<String>,
    pub(super) airports: Option<Vec<String>>,
    pub(super) helipad: bool,
}
impl Access {
    pub(super) fn read(s: &Section) -> Self {
        Self {
            needed: codes(s, "RequiredHouses"),
            barred: codes(s, "ForbiddenHouses"),
            level: value(s, "TechLevel", 0),
            limit: value(s, "BuildLimit", i32::MAX),
            alternatives: codes(s, "PrerequisiteOverride"),
            airports: yes(s, "AirportBound", false).then(|| codes(s, "Dock")),
            helipad: yes(s, "Helipad", false),
            special: [
                "RequiresStolenAlliedTech",
                "RequiresStolenSovietTech",
                "RequiresStolenThirdTech",
            ]
            .iter()
            .any(|k| yes(s, k, false)),
        }
    }
    pub(super) fn allows(&self, seat: &str) -> bool {
        !self.special
            && (self.needed.is_empty() || self.needed.iter().any(|c| c.eq_ignore_ascii_case(seat)))
            && (self.barred.is_empty()
                || !seat.is_empty() && !self.barred.iter().any(|c| c.eq_ignore_ascii_case(seat)))
    }
}
#[cfg(test)]
mod tests {
    use super::super::{Book, tests::compile};

    fn opens(b: &Book, product: &str, addition: &str, owned: &[&str], seat: &str) -> bool {
        let v = super::super::unlocks::tests::state(owned, seat);
        let w = crate::world::World::read(&v).unwrap();
        b.unlocks(&w, false).opens(product, &[addition])
    }
    const TECH: &str = "[General]\nPrerequisiteRadar=ALPHA,OTHER\nPrerequisiteTech=TOWER\nPrerequisiteProc=DROP\nPrerequisiteProcAlternate=PACKED\n[BuildingTypes]\n1=YARD\n2=ALPHA\n3=OTHER\n4=TOWER\n5=WORKS\n6=DROP\n7=NEW\n[VehicleTypes]\n1=UNIT\n2=PACKED\n3=NEWUNIT\n[ALPHA]\nPower=-10\n[OTHER]\nPower=-20\n[NEW]\nPower=-15\n[YARD]\nFactory=BuildingType\n[WORKS]\nFactory=UnitType\n[TOWER]\nPrerequisite=WORKS,radar,PROC\n[UNIT]\nPrerequisite=WORKS,TECH\nRequiredHouses=Russians\n[NEWUNIT]\nPrerequisite=RADAR\nForbiddenHouses=Alliance\n";
    #[test]
    fn group_alternatives_are_not_unique_dependencies() {
        let b = compile(TECH);
        assert!(opens(
            &b,
            "TOWER",
            "ALPHA",
            &["YARD", "WORKS", "PACKED"],
            "Russians"
        ));
        assert!(opens(&b, "TOWER", "OTHER", &["YARD", "WORKS", "DROP"], ""));
        assert!(!opens(
            &b,
            "TOWER",
            "ALPHA",
            &["YARD", "WORKS", "PACKED", "OTHER"],
            ""
        ));
        assert!(!opens(&b, "TOWER", "ALPHA", &["YARD", "WORKS"], ""));
        assert!(!opens(&b, "TOWER", "ALPHA", &["WORKS", "PACKED"], ""));
        assert!(!b.requires("TOWER", "ALPHA"));
        assert!(b.requires("TOWER", "WORKS"));
    }
    #[test]
    fn country_factory_and_rule_overrides_constrain_projected_counters() {
        let b = compile(TECH);
        assert!(opens(&b, "UNIT", "TOWER", &["WORKS"], "Russians"));
        assert!(!opens(&b, "UNIT", "TOWER", &["WORKS"], "Alliance"));
        assert!(!opens(&b, "UNIT", "TOWER", &["WORKS"], ""));
        assert!(!opens(&b, "NEWUNIT", "ALPHA", &["WORKS"], "Alliance"));
        assert!(!opens(&b, "NEWUNIT", "ALPHA", &["YARD"], "French"));
        assert!(opens(&b, "NEWUNIT", "ALPHA", &["WORKS"], "French"));
        let b = compile(&format!("{TECH}[General]\nPrerequisiteRadar=NEW\n"));
        assert!(!opens(&b, "NEWUNIT", "ALPHA", &["WORKS"], "French"));
        assert!(opens(&b, "NEWUNIT", "NEW", &["WORKS"], "French"));
    }
}
