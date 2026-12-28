//! An answer to tanks. As long as the rival owns more of them, a refinery is
//! a gift to him: he takes it before it has paid. The gap closes with own
//! tanks, and until the factory catches up with soldiers whose weapon
//! ignores armor. They need nothing but a barracks.
use super::*;
use crate::{combat::Activity, operations::balance::fights, production::Production};

/// One tank more or less is no gap.
const TANK: i64 = 900;
/// Soldiers that answer one tank, at most this many in total.
const MOST: usize = 6;
/// The same while his tanks are close or the purse is full. Dug in, a man with
/// missiles outranges a tank, no tank runs over him, and four hundred credits
/// buy as much fire and four times as much life as in a tank. A house lost with
/// 13,000 credits because its barracks had stopped at six of them.
const LINE: usize = 14;
/// Credits that nothing else needs any more.
const RICH: i32 = 3_000;
/// Tanks this close to the yard leave no time for a factory.
const NEAR: i32 = 40;

/// Whether growth waits, and how many anti-armor soldiers are wanted.
fn verdict(foe: i64, own: i64, crew: usize, near: bool, most: usize) -> (bool, usize) {
    let gap = foe - own;
    if foe < 2 * TANK && !(near && foe >= TANK) || gap < TANK {
        return (false, 0);
    }
    // Two of them cost as much as one tank and beat it.
    let wanted = (gap / TANK) as usize + usize::from(near);
    (true, wanted.min(most).saturating_sub(crew))
}

fn heavy(t: &Turn, code: &str, category: &str) -> bool {
    let s = t.book.get(code, category, 0, None);
    category == "vehicle" && fights(&s) && s.price >= 600 && !t.book.has_role(code, Role::Miner)
}

/// Living value of the remembered rival tanks, and whether they are close.
fn rival(t: &Turn) -> (i64, bool) {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| !c.fixed && heavy(t, &c.code, &c.category))
        .fold((0, false), |(sum, near), c| {
            let price = i64::from(t.book.get(&c.code, &c.category, 0, None).price);
            (
                sum + price * i64::from(c.quality.clamp(40, 100)) / 100,
                near || c.cell.d(t.w.home) <= NEAR * NEAR,
            )
        })
}

fn own(t: &Turn) -> i64 {
    t.w.units
        .iter()
        .filter(|u| heavy(t, u.code, u.category))
        .map(|u| i64::from(t.book.profile(*u).price) * i64::from(u.hp.unwrap_or(100)) / 100)
        .sum()
}

/// Soldiers with a weapon against heavy armor, by side.
const CREW: &[&str] = &["SHK", "GGI", "BRUTE"];

/// The part of the hidden army that the belief expects on tracks. A rival who
/// owns a crowd has spent his money on soldiers.
fn unseen(hidden: i64, crowd: usize, tanks: bool) -> i64 {
    if !tanks {
        return 0;
    }
    (hidden - crowd as i64 * 100).max(0) * 3 / 4
}

fn look(t: &Turn) -> (bool, usize, bool) {
    let (mut foe, near) = rival(t);
    if t.policy.knobs.on("armor-forecast")
        && t.policy.knobs.on("armor-prior")
        && !t.policy.maritime()
    {
        let doubts = t.intel.knowledge.doubts.values();
        foe += doubts
            .map(|d| unseen(d.hidden, d.crowd, foe > 0 || d.armored))
            .max()
            .unwrap_or(0);
        // Nine tanks in the fog were once two tanks as soon as they had left.
        let fleets = t.intel.knowledge.doubts.values().map(|d| d.fleet);
        foe = foe.max(fleets.max().unwrap_or(0));
    } else if t.policy.knobs.on("armor-forecast")
        && let Some(p) = t.intel.knowledge.primary()
    {
        foe += unseen(
            p.belief.expected_hidden_army,
            p.crowd,
            foe > 0 || p.factories > 0,
        );
    }
    let most = if near && line(t) { LINE } else { MOST };
    let (behind, wanted) = verdict(foe, own(t), t.w.count(CREW), near, most);
    (behind, wanted, near)
}

fn line(t: &Turn) -> bool {
    t.policy.knobs.on("missile-line") && !t.policy.maritime()
}

/// Men that a full purse still pays for, whoever is ahead in tanks.
fn spare(foe: i64, crew: usize, cash: i32) -> usize {
    if foe < TANK || cash < RICH {
        return 0;
    }
    LINE.saturating_sub(crew)
}

/// Whether the next of these men comes before every other purchase.
pub(super) fn urgent(t: &Turn, code: &str) -> bool {
    if !CREW.contains(&code) || !line(t) {
        return false;
    }
    let (_, wanted, near) = look(t);
    near && wanted > 0
}

/// Whether he comes before the next tank although nobody is near yet. Two of
/// them cost as much as one tank and beat it, but they need two minutes until
/// they stand in line. One of them waited at seven percent for 1,500 frames
/// while a tank and a harvester took the money, and nine heavy tanks met two
/// men with missiles.
pub(super) fn pending(t: &Turn, code: &str) -> bool {
    CREW.contains(&code) && t.policy.knobs.on("armor-early") && line(t) && look(t).1 > 0
}

/// Work on another man that is thrown away for one with missiles, in credits.
/// The refund is full, so only the time is lost, and less of it than the next
/// man would take.
const SUNK: i32 = 300;

/// Whether this man takes the place of one who can stop a tank. Between the
/// frames 9,000 and 18,000 of eight games the only barracks trained rocketeers,
/// commandos and riflemen for a third of the time in which there was money,
/// while five to nine heavy tanks drove through the base.
fn usurps(code: &str, category: &str) -> bool {
    category == "infantry" && !CREW.contains(&code) && !code.ends_with("ENGINEER")
}

fn missing(t: &Turn) -> bool {
    t.policy.knobs.on("armor-lane")
        && line(t)
        && (t.w.offers.iter()).any(|a| a["kind"] == "produce" && CREW.contains(&text(a, "type")))
        && t.intel.knowledge.primary().is_none_or(|p| p.crowd < 14)
        && look(t).1 > 0
}

/// Takes such a man out of the barracks while the tanks are ahead.
pub(super) fn clear_lane<'a>(t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
    let Some(head) = list(t.w.view, "production")
        .iter()
        .find(|q| text(q, "category") == "infantry")
    else {
        return;
    };
    let code = text(head, "type");
    let done = num(head, "progress").unwrap_or(100);
    let price = t.book.get(code, "infantry", 0, None).price;
    if !usurps(code, "infantry")
        || head["state"] == "ready"
        || done >= focus::NEARLY
        || price * done / 100 > SUNK
        || !missing(t)
    {
        return;
    }
    if let Some(x) = (t.w.offers.iter())
        .find(|x| x["kind"] == "cancel" && x["category"] == "infantry" && x["type"] == code)
    {
        out.push((251, Offered(x)));
        a.events.push("armor_lane_cleared");
    }
}

/// Rival aircraft that shoot. A spy plane is no reason for flak.
fn raided(t: &Turn) -> bool {
    t.intel.knowledge.contacts.iter().any(|c| {
        let s = t.book.get(&c.code, &c.category, 0, None);
        let armed = if flak::strict(t) {
            flak::raider(&s, true)
        } else {
            s.primary.base > 0
        };
        s.air && armed
    })
}

/// Growth beyond the second refinery and the fourth worker waits, and so does
/// everything that neither stops a tank nor feeds the factory.
pub(super) fn premature(t: &Turn, code: &str) -> bool {
    if !t.policy.knobs.on("armor-gap") {
        return false;
    }
    let dock = t.book.kind(code) == Kind::Refinery && count_kind(t.w, t.book, Kind::Refinery) >= 2;
    let worker = t.book.has_role(code, Role::Miner)
        && t.w.count_codes(t.book.codes_of_role(Role::Miner)) >= 4;
    let kind = t.book.kind(code);
    let luxury = matches!(kind, Kind::Lab | Kind::Superweapon)
        || kind == Kind::Defense && !crate::outpost::fortify::ground_gun(t, code) && !raided(t)
        || t.w.offers.iter().any(|a| {
            a["kind"] == "produce"
                && text(a, "type") == code
                && text(a, "category") == "vehicle"
                && !worker
                && !t.book.has_role(code, Role::Miner)
                && !t.book.has_role(code, Role::Mcv)
                && !heavy(t, code, "vehicle")
        }) && !raided(t)
            && t.intel.knowledge.primary().is_none_or(|p| p.crowd < 14);
    if (t.w.offers.iter()).any(|a| {
        a["kind"] == "produce" && text(a, "type") == code && usurps(code, text(a, "category"))
    }) && missing(t)
    {
        return true;
    }
    if !(dock || worker || luxury) {
        return false;
    }
    let (behind, _, near) = look(t);
    // A distant gap can be closed with income, but nearby armor takes priority.
    behind
        && (near
            || !(t.policy.knobs.on("engine-workers")
                && engine::growth(t)
                && (!engine::adaptive(t) || dock || worker)))
}

pub(super) fn request(t: &Turn, p: &Production) -> Option<(u8, String)> {
    if !t.policy.knobs.on("shock-troops") {
        return None;
    }
    let (_, wanted, near) = look(t);
    let rich = line(t) && spare(rival(t).0, t.w.count(CREW), t.w.cash.unwrap_or(0)) > 0;
    if rich && wanted == 0 {
        return next(t, p).map(|c| (206, c));
    }
    // A radiation field kills them on the way. At the gates there is no choice.
    if wanted == 0 || !near && !crate::fronts::eruption::threats(t).is_empty() {
        return None;
    }
    // A neighbouring garrison can outlive many waves of recruits. Let a
    // committed vehicle finish before reopening the infantry line on credit.
    // The same reservation covers a submitted order and a resumed head.
    if t.w.multiple_rivals()
        && t.w.cash.is_some()
        && super::TANK
            .iter()
            .chain(MINER)
            .any(|code| p.requested(code))
        && p.forecast(t, t.policy.knobs.get(P::EconomyAllocateWindow) as u32)
            .shortfall
            > 0
        && !t.intel.targets.iter().any(|e| {
            e.enemy
                && e.object.hp != Some(0)
                && crate::memory::in_striking_distance(t.w.home, e.center(), e.stats)
                && heavy(t, e.object.code, e.object.category)
        })
    {
        return None;
    }
    next(t, p).map(|c| (if near { 241 } else { 233 }, c))
}

/// The man that this side can train now, unless he is ordered already.
fn next(t: &Turn, p: &Production) -> Option<String> {
    CREW.iter()
        .find(|c| {
            t.w.offers
                .iter()
                .any(|a| a["kind"] == "produce" && text(a, "type") == **c)
                && !p.requested(c)
        })
        .map(|c| (*c).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, memory::Memory, rules::tests::compile, strategic::Intel,
        tracking::Registry,
    };
    use serde_json::json;

    #[test]
    fn contested_armor_respects_vehicle_funding_until_a_tank_can_strike() {
        let book = compile(
            "[General]\nBuildSpeed=.7\n[VehicleTypes]\n1=HTNK\n2=HARV\n3=HTK\n[HTNK]\nCost=900\nStrength=400\nArmor=heavy\nSpeed=6\nPrimary=Gun\n[Gun]\nRange=6\nROF=60\nDamage=90\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n[HARV]\nCost=1400\nHarvester=yes\n[HTK]\nCost=500\n[InfantryTypes]\n1=SHK\n[SHK]\nCost=500\n[BuildingTypes]\n1=NACNST\n[NACNST]\nConstructionYard=yes",
        );
        let map = Geography::default();
        for (case, code, distance, expected) in [
            ("held", "HTNK", 9, false),
            ("resumed", "HTNK", 14, false),
            ("miner", "HARV", 14, false),
            ("pending", "HTNK", 14, false),
            ("in-range", "HTNK", 8, true),
            ("funded", "HTNK", 14, true),
            ("unrelated", "HTK", 14, true),
            ("duel", "HARV", 14, true),
        ] {
            let mut p = Production::default();
            let mut v = json!({"tick":100,"frame":1600,"rally":[20,20],"units":[],"terrain":[],"neutralBuildings":[],
                "players":[{"name":"us","own":true},{"name":"red","own":false,"defeated":false},
                           {"name":"blue","own":false,"defeated":case=="duel"}],"allies":[],
                "buildings":[{"id":"y","type":"NACNST","category":"building","x":20,"y":20}],
                "enemies":[{"id":"e","owner":"red","type":"HTNK","category":"vehicle","x":20+distance,"y":20}],
                "actions":[{"id":"crew","kind":"produce","type":"SHK","category":"infantry"},
                           {"id":"car","kind":"produce","type":code,"category":"vehicle"}],
                "production":[{"type":code,"category":"vehicle","state":if case=="resumed" {"building"} else {"paused"},"progress":5}],
                "economy":{"credits":if case=="funded" {5000} else {9},"powerOutput":100,"powerDrain":50}});
            if case == "pending" {
                v["production"] = json!([]);
            }
            for (tick, want) in [(100, expected), (200, true)] {
                v["tick"] = tick.into();
                v["frame"] = (tick * 16).into();
                if tick == 200 {
                    v["production"] = json!([]);
                }
                let w = World::read(&v).unwrap();
                let ids = Registry::default().advance(&w, &book);
                let policy = Default::default();
                let mut intel = Intel::read(&w, &book, policy);
                Memory::default().observe(&w, &map, &book, &mut intel, policy);
                let t = Turn {
                    w: &w,
                    book: &book,
                    ids: &ids,
                    map: &map,
                    intel: &intel,
                    policy,
                };
                p.observe(&t);
                if case == "pending" && tick == 100 {
                    p.submitted(&t, &["car".to_owned()]);
                }
                assert_eq!(
                    request(&t, &p),
                    want.then(|| (241, "SHK".to_owned())),
                    "{case} tick={tick}"
                );
            }
        }
    }

    #[test]
    fn an_even_tank_race_changes_nothing() {
        assert_eq!(verdict(0, 0, 0, false, MOST), (false, 0));
        assert_eq!(
            verdict(900, 0, 0, false, MOST),
            (false, 0),
            "a single scout"
        );
        assert_eq!(verdict(3_600, 3_600, 0, true, MOST), (false, 0));
    }

    #[test]
    fn the_belief_adds_tanks_only_to_a_rival_who_builds_them() {
        assert_eq!(unseen(4_000, 0, true), 3_000);
        assert_eq!(unseen(4_000, 0, false), 0);
        assert_eq!(unseen(4_000, 45, true), 0, "the money went to soldiers");
    }

    #[test]
    fn a_gap_stops_growth_and_calls_for_soldiers() {
        assert_eq!(verdict(6_300, 1_800, 0, false, MOST), (true, 5));
        assert_eq!(verdict(6_300, 1_800, 4, false, MOST), (true, 1));
        assert_eq!(
            verdict(900, 0, 0, true, MOST),
            (true, 2),
            "it is at the gates"
        );
        assert_eq!(verdict(30_000, 0, 0, true, MOST).1, MOST);
    }

    #[test]
    fn a_column_at_the_gates_and_a_full_purse_call_for_a_whole_line() {
        assert_eq!(verdict(8_100, 1_400, 4, true, LINE), (true, 4));
        assert_eq!(verdict(30_000, 0, 0, true, LINE).1, LINE);
        assert_eq!(spare(1_800, 2, RICH), LINE - 2);
        assert_eq!(spare(1_800, LINE, 13_000), 0, "enough of them");
        assert_eq!(spare(1_800, 2, RICH - 1), 0, "tanks need the money");
        assert_eq!(spare(0, 0, 13_000), 0, "he has no tanks");
    }

    /// What the barracks does with `head` at `done` percent while `tanks` of
    /// the rival are known: the orders, and whether another one may be asked.
    fn barracks(head: &str, done: i32, tanks: usize, options: &[&str]) -> (Vec<String>, bool) {
        let book = compile(
            "[VehicleTypes]\n1=HTNK\n[HTNK]\nCost=900\nStrength=400\nArmor=heavy\nSpeed=6\nPrimary=Gun\n[Gun]\nRange=6\nROF=60\nDamage=90\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n[InfantryTypes]\n1=GGI\n2=JUMPJET\n3=ENGINEER\n[GGI]\nCost=400\nStrength=100\n[JUMPJET]\nCost=600\nStrength=125\n[ENGINEER]\nCost=500\nStrength=75\n[BuildingTypes]\n1=GACNST\n[GACNST]\nConstructionYard=yes",
        );
        let enemies = (0..tanks)
            .map(|i| json!({"id":format!("e{i}"),"owner":"red","type":"HTNK","category":"vehicle","x":60+i,"y":60}))
            .collect::<Vec<_>>();
        let mut actions = ["GGI", "JUMPJET", "ENGINEER"]
            .map(|c| json!({"id":format!("make-{c}"),"kind":"produce","type":c,"category":"infantry"}))
            .to_vec();
        actions.push(json!({"id":"stop","kind":"cancel","type":head,"category":"infantry"}));
        let v = json!({"tick":600,"frame":9600,"rally":[20,20],"units":[],"terrain":[],"neutralBuildings":[],
            "buildings":[{"id":"y","type":"GACNST","category":"building","x":20,"y":20,"health":100}],
            "enemies":enemies,"actions":actions,"maxOrdersPerStep":64,
            "production":[{"type":head,"category":"infantry","state":"building","progress":done}],
            "economy":{"credits":2000,"powerOutput":100,"powerDrain":50}});
        let w = World::read(&v).unwrap();
        let policy = crate::options::Options::parse(options.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        let mut map = Geography::default();
        map.update(&w);
        let mut intel = Intel::read(&w, &book, policy);
        Memory::default().observe(&w, &map, &book, &mut intel, policy);
        let ids = Registry::default().advance(&w, &book);
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let mut out = Vec::new();
        clear_lane(&t, &mut Activity::default(), &mut out);
        assert!(!premature(&t, "GGI") && !premature(&t, "ENGINEER"));
        let early = !options.contains(&"armor-early") && tanks > 1;
        assert_eq!(pending(&t, "GGI"), early);
        assert!(
            !pending(&t, "JUMPJET") && !urgent(&t, "GGI"),
            "nobody is near"
        );
        let refused = premature(&t, "JUMPJET");
        (crate::execute::resolve(&w, out), refused)
    }

    #[test]
    fn the_barracks_belongs_to_the_men_with_missiles_while_tanks_are_ahead() {
        let stop = vec!["stop".to_owned()];
        assert_eq!(barracks("JUMPJET", 20, 5, &[]), (stop, true));
        // Half of the work is done, or he is one of them, or repairs bridges.
        assert_eq!(barracks("JUMPJET", 60, 5, &[]), (vec![], true));
        assert_eq!(barracks("GGI", 20, 5, &[]), (vec![], true));
        assert_eq!(barracks("ENGINEER", 20, 5, &[]), (vec![], true));
        // Nobody is ahead, or the rule is off.
        assert_eq!(barracks("JUMPJET", 20, 1, &[]), (vec![], false));
        let off = barracks("JUMPJET", 20, 5, &["--ablate", "armor-lane"]);
        assert_eq!(off, (vec![], false));
        barracks("JUMPJET", 20, 5, &["--ablate", "armor-early"]);
    }
}
