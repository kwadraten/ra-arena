//! How many guns against aircraft the base needs.
//!
//! A spy plane carries a camera as its weapon. It crossed the base in every
//! one of sixteen games, counted as an air force each time, and the house
//! paid a thousand credits for missiles while nine heavy tanks were coming.
use super::*;
use crate::{combat::Activity, production::Production, rules::Stats};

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

/// Sites that shoot at aircraft.
const SITES: [&str; 3] = ["NASAM", "NAFLAK", "YAGGUN"];
/// Hit points of an aircraft that no soldier brings down before it drops bombs.
const HULL: i32 = 1_000;

/// One airship was seen 3,000 frames before it arrived. Nothing was built
/// against it, and it took the yard, the war factory and five more houses. The
/// men shot it down to a quarter of its hull, so two sites would have done it.
pub(crate) fn airship(s: &Stats) -> bool {
    s.air && s.full >= HULL && raider(s, true)
}

/// Airships that are on their way as far as we know.
pub(super) fn ships(t: &Turn) -> usize {
    if !t.policy.knobs.on("airship") {
        return 0;
    }
    let k = &t.intel.knowledge;
    k.doubts.values().map(|d| d.ships).sum()
}

/// First frame in which a site stands against missiles that nobody has seen
/// yet. The first siege ship of a Soviet house fired between 13,000 and 14,800,
/// and a site takes 700 frames.
const ROOF: u32 = 11_500;

/// Ships that shell the base with missiles or planes, as far as we know.
///
/// Four missiles take a war factory, and one such ship fires them within 200
/// frames. In all six games that were not won on one map the first site stood
/// 2,000 to 7,000 frames after the first missile, and it was the only one.
pub(super) fn sieges(t: &Turn) -> usize {
    if !t.policy.knobs.on("sea-roof") {
        return 0;
    }
    let k = &t.intel.knowledge;
    k.doubts.values().map(|d| d.sieges).sum()
}

/// Whether such a ship is to be expected although none was seen.
pub(super) fn foreseen(t: &Turn) -> bool {
    t.policy.knobs.on("sea-roof") && t.w.frame >= ROOF && harbour::active(t) && t.w.faces_soviets()
}

/// Sites that this many airships or siege ships are worth. Two sites shoot down
/// the first one before it has crossed the last ten cells and another house. A
/// volley has two missiles, and one site stops one of them.
fn enough(ships: usize, foreseen: bool) -> usize {
    match ships {
        0 => usize::from(foreseen),
        n => (n + 1).min(MOST),
    }
}

/// Current and required cover. Selling a site and ordering another one
/// should agree on how many are needed.
fn cover(t: &Turn) -> (usize, usize) {
    let sites = |b: &&Object| SITES.contains(&b.code);
    let standing = t.w.bases.iter().filter(sites).count();
    (standing, enough(ships(t) + sieges(t), foreseen(t)))
}

pub(super) fn protects(t: &Turn, code: &str) -> bool {
    if !SITES.contains(&code) {
        return false;
    }
    let (standing, wanted) = cover(t);
    standing > 0 && wanted >= standing
}

fn missing(t: &Turn) -> usize {
    let (standing, wanted) = cover(t);
    wanted.saturating_sub(standing)
}

/// A site without current does not shoot.
fn dark(t: &Turn) -> bool {
    t.w.surplus.is_some_and(|v| v < 50)
}

/// Whether this comes before every other purchase.
pub(super) fn urgent(t: &Turn, code: &str) -> bool {
    (SITES.contains(&code) || t.book.kind(code) == Kind::Power && dark(t)) && missing(t) > 0
}

/// Whether a finished site goes up at once.
pub(crate) fn awaited(t: &Turn, code: &str) -> bool {
    t.policy.knobs.on("sea-roof") && SITES.contains(&code) && missing(t) > 0
}

/// What to order against them.
pub(super) fn requests(t: &Turn, p: &Production) -> Vec<(u8, String)> {
    if missing(t) == 0 {
        return Vec::new();
    }
    let offer = |fits: &dyn Fn(&str) -> bool| {
        (t.w.offers.iter())
            .filter(|x| x["kind"] == "produce")
            .map(|x| text(x, "type"))
            .filter(|c| fits(c) && !p.requested(c))
            .min_by_key(|c| (t.book.get(c, "building", 0, None).price, *c))
            .map(str::to_owned)
    };
    let site = offer(&|c| SITES.contains(&c)).map(|c| (245, c));
    let plant = offer(&|c| dark(t) && t.book.kind(c) == Kind::Power).map(|c| (246, c));
    plant.into_iter().chain(site).collect()
}

/// Takes another gun off the slip. The refund is full.
pub(super) fn clear_slip<'a>(t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
    if missing(t) == 0 {
        return;
    }
    let gun = list(t.w.view, "production").iter().find(|q| {
        text(q, "category") == "defense"
            && !SITES.contains(&text(q, "type"))
            && q["state"] != "ready"
            && num(q, "progress").unwrap_or(100) < focus::NEARLY
    });
    let Some(code) = gun.map(|q| text(q, "type")) else {
        return;
    };
    if let Some(x) = (t.w.offers.iter())
        .find(|x| x["kind"] == "cancel" && x["category"] == "defense" && x["type"] == code)
    {
        out.push((251, Offered(x)));
        a.events.push("flak_slip_cleared");
    }
}

/// The number of sites that the base should have now.
pub(super) fn wanted(t: &Turn) -> usize {
    let known = t.intel.knowledge.contacts.iter().filter_map(|c| {
        let s = t.book.get(&c.code, &c.category, 0, None);
        (!c.fixed && raider(&s, true) && !crate::knowledge::transient(&c.code))
            .then_some(i64::from(s.price))
    });
    sites(known.sum()).max(enough(ships(t) + sieges(t), false))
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

    /// What is ordered, and whether the gun on the slip makes way for it, when
    /// an aircraft was seen `ago` frames before and then left sight.
    fn alarm(
        code: &str,
        ago: u32,
        sites: usize,
        power: i32,
        options: &[&str],
    ) -> (Vec<String>, bool) {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=ZEP\n2=DRED\n3=DEST\n[DRED]\nCost=2000\nStrength=800\nNaval=yes\n[DEST]\nCost=1000\nStrength=600\nNaval=yes\n[ZEP]\nCost=2000\nStrength=2000\nArmor=medium\nSpeed=5\nPrimary=Bomb\nBalloonHover=yes\nConsideredAircraft=yes\n\
             [InfantryTypes]\n1=JUMPJET\n[JUMPJET]\nCost=600\nStrength=125\nPrimary=Bomb\nJumpJet=yes\nConsideredAircraft=yes\n\
             [Bomb]\nDamage=250\nROF=50\nRange=2\nWarhead=HE\n[HE]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
             [BuildingTypes]\n1=GACNST\n2=NASAM\n3=GAPOWR\n4=GTGCAN\n[GACNST]\nConstructionYard=yes\n[NASAM]\nCost=1000\nIsBaseDefense=yes\n\
             [GAPOWR]\nCost=800\nPower=200\n[GTGCAN]\nCost=2000\nIsBaseDefense=yes",
        );
        let category = if code == "JUMPJET" {
            "infantry"
        } else {
            "vehicle"
        };
        let foe = serde_json::json!([{"id":"z","owner":"red","type":code,"category":category,"x":70,"y":20}]);
        let made =
            |c: &str, k: &str| serde_json::json!({"id":c,"kind":"produce","type":c,"category":k});
        let view = |frame: u32, enemies: serde_json::Value| {
            let mut houses = vec![
                serde_json::json!({"id":"y","type":"GACNST","category":"building","x":20,"y":20,"health":100}),
            ];
            houses.extend((0..sites).map(|i| {
                serde_json::json!({"id":format!("s{i}"),"type":"NASAM","category":"defense","x":24+i,"y":20,"health":100})
            }));
            serde_json::json!({"tick":frame/16,"frame":frame,"rally":[20,20],"units":[],"terrain":[],"neutralBuildings":[],
                "buildings":houses,"enemies":enemies,"maxOrdersPerStep":64,
                "players":[{"name":"blue","own":true,"human":true},{"name":"red","own":false,"human":true,"country":"Russians"}],
                "actions":[made("NASAM","defense"),made("GAPOWR","building"),
                    {"id":"stop","kind":"cancel","type":"GTGCAN","category":"defense"}],
                "production":[{"type":"GTGCAN","category":"defense","state":"building","progress":30}],
                "economy":{"credits":1200,"powerOutput":power,"powerDrain":100}})
        };
        let options = crate::options::Options::parse(options.iter().map(|&x| x.into()));
        let policy = options.unwrap().policy;
        let mut memory = crate::memory::Memory::default();
        let mut result = (Vec::new(), false);
        for (frame, enemies) in [(9_600, foe), (9_600 + ago, serde_json::json!([]))] {
            let v = view(frame, enemies);
            let w = World::read(&v).unwrap();
            let mut map = crate::geography::Geography::default();
            map.update(&w);
            let mut intel = crate::strategic::Intel::read(&w, &book, policy);
            memory.observe(&w, &map, &book, &mut intel, policy);
            let ids = crate::tracking::Registry::default().advance(&w, &book);
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &book,
                policy,
            };
            let mut out = Plan::new();
            clear_slip(&t, &mut Activity::default(), &mut out);
            let orders = requests(&t, &Production::default());
            result = (orders.into_iter().map(|x| x.1).collect(), !out.is_empty());
        }
        result
    }

    #[test]
    fn an_airship_out_of_sight_is_still_on_its_way() {
        let nothing = (Vec::<String>::new(), false);
        let site = (vec!["NASAM".to_owned()], true);
        assert_eq!(alarm("ZEP", 1_600, 0, 300, &[]), site);
        assert_eq!(alarm("ZEP", 1_600, 1, 300, &[]), site);
        let dark = alarm("ZEP", 1_600, 0, 100, &[]).0;
        assert_eq!(dark, ["GAPOWR", "NASAM"], "no current, no missiles");
        assert_eq!(alarm("ZEP", 1_600, 2, 300, &[]), nothing, "enough");
        assert_eq!(alarm("ZEP", 9_000, 0, 300, &[]), nothing, "old news");
        assert_eq!(alarm("JUMPJET", 160, 0, 300, &[]), nothing);
        let off = ["--ablate", "airship"];
        assert_eq!(alarm("ZEP", 1_600, 0, 300, &off), nothing);
    }

    #[test]
    fn a_siege_ship_that_left_sight_still_shells_the_base() {
        let nothing = (Vec::<String>::new(), false);
        let site = (vec!["NASAM".to_owned()], true);
        assert_eq!(alarm("DRED", 1_600, 0, 300, &[]), site);
        assert_eq!(alarm("DRED", 1_600, 1, 300, &[]), site);
        assert_eq!(alarm("DRED", 1_600, 2, 300, &[]), nothing, "enough");
        assert_eq!(alarm("DEST", 1_600, 0, 300, &[]), nothing, "no missiles");
        let off = ["--ablate", "sea-roof"];
        assert_eq!(alarm("DRED", 1_600, 0, 300, &off), nothing);
    }

    #[test]
    fn one_site_stands_before_the_first_missile() {
        assert_eq!((enough(0, false), enough(0, true)), (0, 1));
        assert_eq!((enough(1, true), enough(9, false)), (2, MOST));
    }
}
