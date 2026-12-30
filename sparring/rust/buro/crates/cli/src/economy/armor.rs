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

/// Tanks from which on they are a column and not a patrol.
const COLUMN: i64 = 3;
/// Tanks that join it while the men are trained and walk to their places.
const JOINING: i64 = 2;
/// Later the technology of both sides decides, and it must not wait for ever.
const DUEL: u32 = 18_000;

/// Men with missiles that stop a column which is worth this much more than the
/// own tanks. Dug in, a man destroys a heavy tank in 400 frames and the tank
/// him in 285. By the square law five men are a match for four tanks.
fn squad(gap: i64, most: usize) -> usize {
    (gap * 5 / 4 / TANK + JOINING).clamp(0, most as i64) as usize
}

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

/// The tanks in sight, or those that were counted before they left it.
fn counted(t: &Turn) -> i64 {
    let fleets = t.intel.knowledge.doubts.values().map(|d| d.fleet);
    rival(t).0.max(fleets.max().unwrap_or(0))
}

/// Use the same observed armour and valuation when a controller
/// can turn the opposing tanks instead of fighting them head-on.
pub(super) fn column(t: &Turn) -> bool {
    counted(t) >= COLUMN * TANK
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

/// The rifleman whose gun hurts tanks once he lies down. He costs half as much
/// and half the time in the barracks, fires two thirds as much and lasts a
/// quarter longer. He also shoots the desolators that no missile hurts: two of
/// them killed seven men with missiles in front of a yard.
const RIFLE: &str = "E1";
/// Riflemen who stand sentry elsewhere.
const SENTRIES: usize = 5;
/// Men in total when half of them are riflemen.
const MIXED: usize = 20;

/// Whether riflemen share the line with the men with missiles.
fn mixed(t: &Turn) -> bool {
    t.policy.knobs.on("cheap-line") && line(t)
}

/// Whether this man belongs to the line against tanks.
fn serves(t: &Turn, code: &str) -> bool {
    CREW.contains(&code) || code == RIFLE && mixed(t)
}

/// Men with missiles, and riflemen beside them.
fn crew(t: &Turn) -> (usize, usize) {
    let rifles = if mixed(t) {
        t.w.count(&[RIFLE]).saturating_sub(SENTRIES)
    } else {
        0
    };
    (t.w.count(CREW), rifles)
}

fn enough(t: &Turn) -> usize {
    if mixed(t) { MIXED } else { LINE }
}

/// The part of the hidden army that the belief expects on tracks. A rival who
/// owns a crowd has spent his money on soldiers.
fn unseen(hidden: i64, crowd: usize, tanks: bool) -> i64 {
    if !tanks {
        return 0;
    }
    (hidden - crowd as i64 * 100).max(0) * 3 / 4
}

/// The tanks that the rival is believed to own, seen or not.
pub(crate) fn believed(t: &Turn) -> i64 {
    estimate(t).0
}

/// Value of the rival's tanks after the belief, and whether some are close.
fn estimate(t: &Turn) -> (i64, bool) {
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
    (foe, near)
}

fn tank_can_strike(t: &Turn, home: Cell) -> bool {
    t.intel.targets.iter().any(|e| {
        e.enemy
            && e.object.hp != Some(0)
            && crate::memory::in_striking_distance(home, e.center(), e.stats)
            && heavy(t, e.object.code, e.object.category)
    })
}

/// A visible field carrier within interception distance of every barracks
/// can kill the next recruit at the door. A distant sighting says nothing
/// about the exits. A second, clear barracks also leaves a way out.
fn exposed(t: &Turn) -> bool {
    if !t.policy.knobs.on("recruit-safety")
        || !t.policy.knobs.on("field-caution")
        || t.policy.maritime()
    {
        return false;
    }
    let mut doors =
        t.w.bases
            .iter()
            .filter(|b| {
                b.hp != Some(0)
                    && b.raw["underConstruction"] != true
                    && b.raw["online"] != false
                    && t.book.kind(b.code) == Kind::Barracks
            })
            .peekable();
    if doors.peek().is_none()
        || !doors.all(|b| {
            t.intel.targets.iter().any(|e| {
                e.object.category == "infantry"
                    && e.object.hp != Some(0)
                    && crate::combat::screening::reach(e, &t.policy.knobs)
                        .is_some_and(|reach| b.pos.d(e.center()) <= reach * reach)
            })
        })
    {
        return false;
    }
    let recruits =
        t.w.offers
            .iter()
            .copied()
            .filter(|a| a["kind"] == "produce")
            .chain(list(t.w.view, "production"));
    if recruits
        .filter(|a| text(a, "category") == "infantry" && serves(t, text(a, "type")))
        .any(|a| {
            let s = t.book.get(text(a, "type"), "infantry", 0, None);
            !s.body_known || s.rad_immune()
        })
    {
        return false;
    }
    // Keep the first pair at a house already within tank range. Men at
    // another base and unbuilt orders cannot defend it.
    !t.w.bases.iter().any(|b| {
        b.hp != Some(0)
            && tank_can_strike(t, b.pos)
            && t.w
                .units
                .iter()
                .filter(|u| {
                    u.hp != Some(0)
                        && CREW.contains(&u.code)
                        && crate::memory::in_striking_distance(b.pos, u.pos, t.book.profile(**u))
                })
                .nth(1)
                .is_none()
    })
}

/// All queue decisions share the same reading of the current observation.
/// Only a missing, viable reinforcement can clear another order or borrow.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Recruitment {
    Covered,
    SpareCashOnly,
    Priority,
}

#[derive(Clone, Copy)]
pub(super) struct Gap {
    behind: bool,
    near: bool,
    crew: (usize, usize),
    recruitment: Recruitment,
}

impl Assessment {
    pub(super) fn exposed_recruit(&self, t: &Turn, code: &str) -> bool {
        serves(t, code) && self.armor_gap(t).recruitment == Recruitment::SpareCashOnly
    }

    fn armor_gap(&self, t: &Turn) -> Gap {
        *self.armor.get_or_init(|| look(t))
    }
}

fn look(t: &Turn) -> Gap {
    let (foe, near) = estimate(t);
    let (own, men) = (own(t), crew(t));
    let crew = men.0 + men.1;
    // It takes 4,500 frames to train that many. When the column is in sight of
    // the yard it is too late: three men met seven tanks.
    let (behind, wanted) = if t.policy.knobs.on("tank-match")
        && line(t)
        && foe >= COLUMN * TANK
        && foe - own >= TANK
    {
        (true, squad(foe - own, enough(t)).saturating_sub(crew))
    } else {
        let most = if near && line(t) { enough(t) } else { MOST };
        verdict(foe, own, crew, near, most)
    };
    let recruitment = if wanted == 0 {
        Recruitment::Covered
    } else if exposed(t) {
        Recruitment::SpareCashOnly
    } else {
        Recruitment::Priority
    };
    Gap {
        behind,
        near,
        crew: men,
        recruitment,
    }
}

/// Whether men are missing against a column that has been counted.
fn short(t: &Turn, report: &Assessment) -> bool {
    t.policy.knobs.on("tank-match")
        && line(t)
        && t.w.frame < DUEL
        && t.intel.knowledge.primary().is_none_or(|p| p.crowd < 14)
        && report.armor_gap(t).recruitment == Recruitment::Priority
        && column(t)
}

/// A melee recruit cannot cover a firing line. When Yuri is training
/// controllers instead, only a captured ranged unit can justify holding
/// other purchases. Keep its reservation through a full infantry queue.
pub(super) fn ranged_recruits() -> impl Iterator<Item = &'static str> {
    CREW.iter().copied().filter(|&code| code != "BRUTE")
}
fn has_recruits(t: &Turn) -> bool {
    !crate::campaign::mobile_mines(t)
        || t.w
            .offers
            .iter()
            .filter(|a| a["kind"] == "produce")
            .copied()
            .chain(list(t.w.view, "production"))
            .any(|a| ranged_recruits().any(|c| c == text(a, "type")))
}

fn line(t: &Turn) -> bool {
    t.policy.knobs.on("missile-line")
        && !t.policy.maritime()
        && has_recruits(t)
        && !frugal::crew_ready(t)
}

/// Credits left over by the other lines, with a barracks that stands idle.
const LEFT: i32 = 800;

/// Men that a full purse still pays for, whoever is ahead in tanks. The
/// barracks was empty in half of all steps with more than `LEFT` credits.
fn spare(foe: i64, crew: usize, cash: i32, idle: bool) -> usize {
    let (purse, most) = if idle { (LEFT, MIXED) } else { (RICH, LINE) };
    if foe < TANK || cash < purse {
        return 0;
    }
    most.saturating_sub(crew)
}

/// Whether the barracks has nothing to do and may train for the line.
fn idle(t: &Turn) -> bool {
    t.policy.knobs.on("idle-barracks")
        && mixed(t)
        && t.w.frame < DUEL
        && !frugal::calm(t)
        && !frugal::establishing(t)
        && (list(t.w.view, "production").iter()).all(|q| text(q, "category") != "infantry")
}

/// Whether this soldier stops tanks.
pub(crate) fn stops_tanks(t: &Turn, code: &str) -> bool {
    serves(t, code)
}

/// Whether tanks are close to the base.
pub(super) fn close(t: &Turn) -> bool {
    rival(t).1
}

/// Whether the next of these men comes before every other purchase.
pub(super) fn urgent(t: &Turn, report: &Assessment, code: &str) -> bool {
    if !serves(t, code) || !line(t) {
        return false;
    }
    let gap = report.armor_gap(t);
    gap.near && gap.recruitment == Recruitment::Priority
}

/// Whether he comes before the next tank although nobody is near yet. Two of
/// them cost as much as one tank and beat it, but they need two minutes until
/// they stand in line. One of them waited at seven percent for 1,500 frames
/// while a tank and a harvester took the money, and nine heavy tanks met two
/// men with missiles.
pub(super) fn pending(t: &Turn, report: &Assessment, code: &str) -> bool {
    serves(t, code)
        && t.policy.knobs.on("armor-early")
        && line(t)
        && report.armor_gap(t).recruitment == Recruitment::Priority
}

/// Work on another man that is thrown away for one with missiles, in credits.
/// The refund is full, so only the time is lost, and less of it than the next
/// man would take.
const SUNK: i32 = 300;

/// Whether this man takes the place of one who can stop a tank. Between the
/// frames 9,000 and 18,000 of eight games the only barracks trained rocketeers,
/// commandos and riflemen for a third of the time in which there was money,
/// while five to nine heavy tanks drove through the base.
fn usurps(t: &Turn, code: &str, category: &str) -> bool {
    category == "infantry" && !serves(t, code) && !code.ends_with("ENGINEER")
}

fn missing(t: &Turn, report: &Assessment) -> bool {
    t.policy.knobs.on("armor-lane")
        && line(t)
        && (t.w.offers.iter()).any(|a| a["kind"] == "produce" && CREW.contains(&text(a, "type")))
        && t.intel.knowledge.primary().is_none_or(|p| p.crowd < 14)
        && report.armor_gap(t).recruitment == Recruitment::Priority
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
    if !usurps(t, code, "infantry")
        || head["state"] == "ready"
        || done >= focus::NEARLY
        || price * done / 100 > SUNK
        || !missing(t, &a.assessment)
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

/// Takes light vehicles and spare workers off the belt while men are missing.
/// A paused scout car held it for 1,500 frames, with a tank behind it.
pub(super) fn clear_belt<'a>(
    t: &Turn<'_, 'a>,
    workers: usize,
    a: &mut Activity,
    out: &mut Plan<'a>,
) {
    let queue = list(t.w.view, "production");
    let found = queue.iter().find_map(|q| {
        let code = text(q, "type");
        let price = t.book.get(code, "vehicle", 0, None).price;
        let done = num(q, "progress").unwrap_or(100);
        (text(q, "category") == "vehicle"
            && q["state"] != "ready"
            && done < focus::NEARLY
            && (price * done / 100 <= SUNK
                && (light(t, &a.assessment, code) || spare_worker(t, code))
                && short(t, &a.assessment)
                || price * done / 100 <= kennel::SUNK
                    && a.assessment.escort(t).yields(t, workers, code)))
        .then_some(code)
    });
    let Some(code) = found else {
        return;
    };
    if let Some(x) = (t.w.offers.iter())
        .find(|x| x["kind"] == "cancel" && x["category"] == "vehicle" && x["type"] == code)
    {
        out.push((251, Offered(x)));
        a.events.push("armor_belt_cleared");
    }
}

fn spare_worker(t: &Turn, code: &str) -> bool {
    t.book.has_role(code, Role::Miner)
        && t.w.count_codes(t.book.codes_of_role(Role::Miner)) >= frugal::staff(t)
}

/// A vehicle that neither stops a tank nor earns anything.
fn light(t: &Turn, report: &Assessment, code: &str) -> bool {
    !t.book.has_role(code, Role::Miner)
        && !t.book.has_role(code, Role::Mcv)
        && !heavy(t, code, "vehicle")
        && !raided(t)
        && report.escort(t).wanted() != Some(code)
}

/// Rival aircraft that shoot. A spy plane is no reason for flak.
fn raided(t: &Turn) -> bool {
    if flak::ships(t) > 0 {
        return true;
    }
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
pub(super) fn premature(t: &Turn, report: &Assessment, code: &str) -> bool {
    // The island buyer may have no land tanks on offer at all. Keep the
    // alarm for local defenders but leave the tech and mining queues to it.
    if !t.policy.knobs.on("armor-gap") || harbour::active(t) || !has_recruits(t) {
        return false;
    }
    let dock = t.book.kind(code) == Kind::Refinery && count_kind(t.w, t.book, Kind::Refinery) >= 2;
    let worker = spare_worker(t, code);
    let kind = t.book.kind(code);
    let luxury = matches!(kind, Kind::Lab | Kind::Superweapon)
        || kind == Kind::Defense && !crate::outpost::fortify::ground_gun(t, code) && !raided(t)
        || t.w.offers.iter().any(|a| {
            a["kind"] == "produce"
                && text(a, "type") == code
                && text(a, "category") == "vehicle"
                && light(t, report, code)
        }) && t.intel.knowledge.primary().is_none_or(|p| p.crowd < 14);
    if (t.w.offers.iter()).any(|a| {
        a["kind"] == "produce" && text(a, "type") == code && usurps(t, code, text(a, "category"))
    }) && missing(t, report)
    {
        return true;
    }
    // A radar and power for later cost as much as five of the missing men.
    let later = kind == Kind::Radar || kind == Kind::Power && t.w.surplus.is_some_and(|v| v >= 0);
    if later && short(t, report) {
        return true;
    }
    if !(dock || worker || luxury) {
        return false;
    }
    let gap = report.armor_gap(t);
    // A distant gap can be closed with income, but nearby armor takes priority.
    gap.behind
        && (gap.near
            || !(t.policy.knobs.on("engine-workers")
                && engine::growth(t)
                && (!engine::adaptive(t) || dock || worker)))
}

/// Whether men are trained although somebody carries a field with him. One
/// desolator on his way stopped the barracks for three thousand frames, and
/// then nine tanks met the two men who had come before. The line waits beside
/// the yard, where many rifles reach him before he has settled down.
fn braves(t: &Turn) -> bool {
    t.policy.knobs.on("men-anyway") && line(t) && estimate(t).0 >= COLUMN * TANK
}

pub(super) fn request(t: &Turn, report: &Assessment, p: &Production) -> Option<(u8, String)> {
    if !t.policy.knobs.on("shock-troops") || !has_recruits(t) {
        return None;
    }
    let gap = report.armor_gap(t);
    if gap.recruitment == Recruitment::Covered {
        let cash = t.w.cash.unwrap_or(0);
        let (missiles, rifles) = gap.crew;
        let rich = line(t) && spare(rival(t).0, missiles, cash, false) > 0
            || idle(t) && spare(counted(t), missiles + rifles, cash, true) > 0;
        return if rich {
            next(t, p, gap.crew).map(|c| (206, c))
        } else {
            None
        };
    }
    if !gap.near && !braves(t) && t.intel.knowledge.remembers_radiation_infantry(t.book) {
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
        && !tank_can_strike(t, t.w.home)
    {
        return None;
    }
    let code = next(t, p, gap.crew)?;
    let priority = if gap.recruitment == Recruitment::SpareCashOnly {
        206
    } else if gap.near {
        241
    } else {
        233
    };
    Some((priority, code))
}

/// The man that this side can train now, unless he is ordered already.
fn next(t: &Turn, p: &Production, (missiles, rifles): (usize, usize)) -> Option<String> {
    let rifle = (mixed(t) && rifles < missiles).then_some(&RIFLE);
    (rifle.into_iter().chain(CREW))
        .find(|c| {
            t.w.offers
                .iter()
                .any(|a| a["kind"] == "produce" && text(a, "type") == **c)
                && !p.requested(c)
        })
        .map(|c| (*c).to_owned())
}

#[cfg(test)]
mod pressure;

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
                    request(&t, &Assessment::default(), &p),
                    want.then(|| (241, "SHK".to_owned())),
                    "{case} tick={tick}"
                );
            }
        }
    }

    #[test]
    fn a_counted_column_is_matched_before_it_comes() {
        // Seven heavy tanks against two medium ones.
        assert_eq!(squad(7 * 900 - 1_400, LINE), 8);
        assert_eq!(squad(3 * 900, LINE), 5);
        assert_eq!(squad(40_000, LINE), LINE);
        assert_eq!(squad(40_000, MIXED), MIXED);
        assert!(squad(900, LINE) >= 1);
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
        assert_eq!(spare(1_800, 2, RICH, false), LINE - 2);
        assert_eq!(spare(1_800, LINE, 13_000, false), 0, "enough of them");
        assert_eq!(spare(1_800, 2, RICH - 1, false), 0, "tanks need the money");
        assert_eq!(spare(0, 0, 13_000, false), 0, "he has no tanks");
        assert_eq!(
            spare(1_800, 2, LEFT, true),
            MIXED - 2,
            "nobody else needs it"
        );
        assert_eq!(spare(1_800, 2, LEFT - 1, true), 0);
        assert_eq!(spare(1_800, MIXED, 13_000, true), 0);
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
        let mut activity = Activity::default();
        clear_lane(&t, &mut activity, &mut out);
        let report = &activity.assessment;
        assert!(!premature(&t, report, "GGI") && !premature(&t, report, "ENGINEER"));
        let early = !options.contains(&"armor-early") && tanks > 1;
        assert_eq!(pending(&t, report, "GGI"), early);
        assert!(
            !pending(&t, report, "JUMPJET") && !urgent(&t, report, "GGI"),
            "nobody is near"
        );
        let refused = premature(&t, report, "JUMPJET");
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

    /// What the war factory does with `head` at `done` percent, and whether a
    /// radar, one more plant and a pillbox may be ordered.
    fn belt(
        head: &str,
        done: i32,
        tanks: usize,
        frame: u32,
        off: bool,
    ) -> (Vec<String>, [bool; 3]) {
        let book = compile(
            "[VehicleTypes]\n1=HTNK\n2=FV\n3=CMIN\n4=MTNK\n[HTNK]\nCost=900\nStrength=400\nArmor=heavy\nSpeed=6\nPrimary=Gun\n[MTNK]\nCost=700\nStrength=300\nArmor=heavy\nSpeed=7\nPrimary=Gun\n[FV]\nCost=600\nStrength=200\nSpeed=10\n[CMIN]\nCost=1400\nHarvester=yes\nStrength=1000\n[Gun]\nRange=6\nROF=60\nDamage=90\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n[InfantryTypes]\n1=GGI\n[GGI]\nCost=400\nStrength=100\n[BuildingTypes]\n1=GACNST\n2=GAAIRC\n3=GAPOWR\n4=GAPILL\n[GACNST]\nConstructionYard=yes\n[GAAIRC]\nRadar=yes\nCost=1000\n[GAPOWR]\nPower=200\nCost=800\n[GAPILL]\nCost=500\nIsBaseDefense=yes\nPrimary=Gun",
        );
        let enemies = (0..tanks)
            .map(|i| json!({"id":format!("e{i}"),"owner":"red","type":"HTNK","category":"vehicle","x":70+i,"y":70}))
            .collect::<Vec<_>>();
        let mut actions =
            vec![json!({"id":"man","kind":"produce","type":"GGI","category":"infantry"})];
        actions.extend(
            ["GAAIRC", "GAPOWR"]
                .map(|c| json!({"id":c,"kind":"produce","type":c,"category":"building"})),
        );
        actions.push(json!({"id":"gun","kind":"produce","type":"GAPILL","category":"defense"}));
        actions.push(json!({"id":"stop","kind":"cancel","type":head,"category":"vehicle"}));
        let miners = (0..4)
            .map(|i| json!({"id":format!("m{i}"),"type":"CMIN","category":"vehicle","x":22+i,"y":20,"health":100}))
            .collect::<Vec<_>>();
        let v = json!({"tick":frame/16,"frame":frame,"rally":[20,20],"units":miners,"terrain":[],"neutralBuildings":[],
            "buildings":[{"id":"y","type":"GACNST","category":"building","x":20,"y":20,"health":100}],
            "enemies":enemies,"actions":actions,"maxOrdersPerStep":64,
            "production":[{"type":head,"category":"vehicle","state":"paused","progress":done}],
            "economy":{"credits":600,"powerOutput":100,"powerDrain":50}});
        let w = World::read(&v).unwrap();
        let options = ["--ablate", "tank-match"];
        let options = options.iter().take(if off { 2 } else { 0 });
        let policy = crate::options::Options::parse(options.map(|&x| x.into()))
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
        let mut activity = Activity::default();
        clear_belt(&t, miners.len(), &mut activity, &mut out);
        let report = &activity.assessment;
        let waits = ["GAAIRC", "GAPOWR", "GAPILL"].map(|c| premature(&t, report, c));
        (crate::execute::resolve(&w, out), waits)
    }

    #[test]
    fn a_scout_car_leaves_the_belt_while_a_column_is_unanswered() {
        let stop = vec!["stop".to_owned()];
        assert_eq!(
            belt("FV", 9, 5, 9_600, false),
            (stop.clone(), [true, true, false])
        );
        assert_eq!(belt("CMIN", 9, 5, 9_600, false).0, stop, "the fifth one");
        // Half of it is paid, or it is a tank.
        assert!(belt("FV", 60, 5, 9_600, false).0.is_empty());
        assert!(belt("MTNK", 9, 5, 9_600, false).0.is_empty());
        // Two tanks are a patrol, and late in the game technology decides.
        assert_eq!(belt("FV", 9, 2, 9_600, false), (vec![], [false; 3]));
        assert_eq!(belt("FV", 9, 5, DUEL, false), (vec![], [false; 3]));
        assert_eq!(belt("FV", 9, 5, 9_600, true), (vec![], [false; 3]));
    }

    /// What the barracks is asked for with these men in front of six tanks.
    fn recruit(men: &[(&str, usize)], options: &[&str]) -> Option<String> {
        recruit_against(&[("HTNK", 6)], men, options)
    }

    fn recruit_against(
        foes: &[(&str, usize)],
        men: &[(&str, usize)],
        options: &[&str],
    ) -> Option<String> {
        let book = compile(
            "[VehicleTypes]\n1=HTNK\n[HTNK]\nCost=900\nStrength=400\nArmor=heavy\nSpeed=6\nPrimary=Gun\n[Gun]\nRange=6\nROF=60\nDamage=90\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n[InfantryTypes]\n1=GGI\n2=E1\n3=DESO\n[GGI]\nCost=400\nStrength=100\n[E1]\nCost=200\nStrength=125\n\
             [DESO]\nCost=600\nStrength=150\nDeployer=yes\nDeployFire=yes\nPrimary=Gun\nSecondary=Field\n[Field]\nDamage=1\nROF=60\nRange=1\nRadLevel=500\nWarhead=Rad\n[Rad]\nCellSpread=10\nRadiation=yes\nVerses=100%,100%,100%,50%,10%,10%,0%,0%,0%,100%,100%\n\
             [BuildingTypes]\n1=GACNST\n[GACNST]\nConstructionYard=yes",
        );
        let units = (men.iter())
            .flat_map(|&(code, n)| (0..n).map(move |i| (code, i)))
            .map(|(c, i)| json!({"id":format!("{c}{i}"),"type":c,"category":"infantry","x":22+i,"y":24,"health":100}))
            .collect::<Vec<_>>();
        let enemies = (foes.iter())
            .flat_map(|&(code, n)| (0..n).map(move |i| (code, i)))
            .map(|(c, i)| {
                let lane = if c == "HTNK" { "vehicle" } else { "infantry" };
                json!({"id":format!("e{c}{i}"),"owner":"red","type":c,"category":lane,"x":90+i,"y":90})
            })
            .collect::<Vec<_>>();
        let v = json!({"tick":600,"frame":9600,"rally":[20,20],"units":units,"terrain":[],"neutralBuildings":[],
            "buildings":[{"id":"y","type":"GACNST","category":"building","x":20,"y":20,"health":100}],
            "enemies":enemies,"maxOrdersPerStep":64,"production":[],
            "actions":[{"id":"m","kind":"produce","type":"GGI","category":"infantry"},
                       {"id":"r","kind":"produce","type":"E1","category":"infantry"}],
            "economy":{"credits":900,"powerOutput":100,"powerDrain":50}});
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
        assert_eq!(stops_tanks(&t, "E1"), !options.contains(&"cheap-line"));
        request(&t, &Assessment::default(), &Production::default()).map(|r| r.1)
    }

    #[test]
    fn a_desolator_far_away_does_not_close_the_barracks_before_a_column() {
        let men = [("GGI", 1), ("E1", 5)];
        let column = [("HTNK", 6), ("DESO", 1)];
        assert_eq!(recruit_against(&column, &men, &[]).as_deref(), Some("E1"));
        let off = ["--ablate", "men-anyway"];
        assert_eq!(recruit_against(&column, &men, &off), None);
        // Two tanks are a patrol, and the field would only kill the men.
        let patrol = [("HTNK", 2), ("DESO", 1)];
        let idle = ["--ablate", "idle-barracks"];
        assert_eq!(recruit_against(&patrol, &[], &idle), None);
        assert!(recruit_against(&patrol[..1], &[], &idle).is_some());
    }

    #[test]
    fn riflemen_and_missiles_take_turns() {
        assert_eq!(recruit(&[], &[]).as_deref(), Some("GGI"));
        // The first five riflemen stand sentry.
        assert_eq!(
            recruit(&[("GGI", 1), ("E1", 5)], &[]).as_deref(),
            Some("E1")
        );
        assert_eq!(
            recruit(&[("GGI", 1), ("E1", 6)], &[]).as_deref(),
            Some("GGI")
        );
        let busy = ["--ablate", "idle-barracks"];
        let men = [("GGI", 5), ("E1", 10)];
        assert_eq!(recruit(&men, &busy), None, "enough for six tanks");
        assert_eq!(recruit(&men, &[]).as_deref(), Some("GGI"), "nothing to do");
        let all = [("GGI", 10), ("E1", 15)];
        assert_eq!(recruit(&all, &[]), None, "enough for everything");
        let off = ["--ablate", "cheap-line"];
        assert_eq!(
            recruit(&[("GGI", 1), ("E1", 5)], &off).as_deref(),
            Some("GGI")
        );
    }
}
