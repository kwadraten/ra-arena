//! Seats parted by water. Nobody walks across, so early soldiers are idle
//! money, and the side that holds the water chooses where the game is played.
//! The purse goes into one chain up to the lab first, then into the ships.
use super::*;
use crate::{airsea::water, campaign::Opening, combat::Activity, investment::Investment};

const DOLPHIN: &str = "DLPH";
const DESTROYER: &str = "DEST";
const CARRIER: &str = "CARRIER";
const CRUISER: &str = "AEGIS";
const ROBOT: &str = "ROBO";
const CONTROL: &str = "GAROBO";
const PILLBOX: &str = "GAPILL";
const EYE: &str = "GASPYSAT";
const COMMANDO: &str = "GHOST";
const JET: &str = "JUMPJET";
/// It needs no ore and no boat, and it strikes again every ten minutes. On an
/// island that runs dry it is the only weapon that never ends.
const STORM: &str = "GAWEAT";
const CANNON: &str = "GTGCAN";

/// Buildings that lead to the first main ship, in order.
const CHAIN: [Kind; 7] = [
    Kind::Power,
    Kind::Refinery,
    Kind::Barracks,
    Kind::Factory,
    Kind::Dock,
    Kind::Radar,
    Kind::Lab,
];

/// What the shore has and what the sea has shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Fleet {
    dolphins: usize,
    destroyers: usize,
    carriers: usize,
    cruisers: usize,
    robots: usize,
    control: bool,
    lab: bool,
    /// Enemy ships seen lately.
    foes: usize,
    sky: bool,
    /// The purse covers the lab and a destroyer.
    rich: bool,
    /// Pillboxes at home.
    boxes: usize,
    /// Enemy transports seen lately, or soldiers of theirs on our ground.
    boats: bool,
    /// The enemy has cheap soldiers and a cheap way to bring them.
    horde: bool,
    /// The satellite stands.
    eye: bool,
    /// Big guns on the shore. Only one country builds them.
    cannons: usize,
    /// Somebody of ours has seen the enemy base.
    met: bool,
    /// Swimmers that kill a soldier with every shot.
    commandos: usize,
    /// A strong group stands ready, and no enemy house is known.
    blind: bool,
    /// The match allows the storm, and none stands yet.
    storm: bool,
    /// Enemy ships that shell the shore from beyond any gun.
    siege: usize,
    jets: usize,
}

/// Cells between the first yard and a dock that its neighbour rule still allows.
const REACH: i32 = 15;

/// Cells around home whose ore belongs to the island.
const FIELD: i32 = 26;

/// Buildings that lead to the first robots, and then to the commandos.
const RAID: [Kind; 5] = [
    Kind::Power,
    Kind::Refinery,
    Kind::Barracks,
    Kind::Factory,
    Kind::Radar,
];

/// End of the time in which a house of the engine is still thinly guarded.
const RUSH: u32 = 10_000;

/// Robots of the first wave.
const WAVE: usize = crate::airsea::landing::CREW;

/// Commandos of the first team.
const SWIMMERS: usize = crate::airsea::swimmers::TEAM;

/// Main ships that hold the water against the ships seen so far. A few more
/// than the rival has win by the square law, and the first four are needed
/// before anything else may sail.
fn pack(foes: usize) -> usize {
    (4 + foes * 3 / 2).min(12)
}

/// Pillboxes that have to stand when the first boat load of twenty conscripts
/// comes ashore. Two of them fall to it, three do not.
fn boxes(f: Fleet) -> usize {
    match (f.horde, f.boats) {
        (true, true) => 4,
        // While warships hold the water, the pack that clears it also stops
        // the boats.
        (true, false) if f.foes > 0 => 1,
        (true, false) | (false, true) => 3,
        _ => 0,
    }
}

/// Wishes in falling priority. The purse is shared, so the order decides.
fn wishes(f: Fleet) -> Vec<(u8, &'static str)> {
    let mut out = vec![];
    // One of them stops a whole boat load, and it needs no lab.
    if f.commandos < usize::from(f.horde || f.boats) {
        out.push((244, COMMANDO));
    }
    // Nothing on such a ship shoots at the sky, and jets need no lab.
    if f.siege > 0 && f.jets < (3 + 3 * f.siege).min(12) {
        out.push((244, JET));
    }
    if !f.lab {
        // Two dolphins cost one destroyer and sink it. Only money that the lab
        // does not need buys a stopgap against ships at the door.
        if f.foes > 0 && f.destroyers < 2 && f.rich {
            out.push((239, DESTROYER));
        }
        return out;
    }
    let held = f.dolphins >= pack(f.foes);
    if !held {
        out.push((239, DOLPHIN));
    }
    let boxes = boxes(f);
    // The gun outranges a destroyer by seven cells, and its shell hits a whole
    // boat load at once.
    if f.dolphins >= 2 && f.boxes >= boxes && f.cannons < usize::from(f.foes > 0 || f.boats) {
        out.push((241, CANNON));
    }
    if f.dolphins >= 2 && f.boxes < boxes {
        out.push((240, PILLBOX));
    }
    if held && f.storm {
        out.push((242, STORM));
    }
    if f.dolphins >= 2 {
        if f.sky && f.cruisers < 1 {
            // The queue serves its head first, and two dolphins cost less.
            out.push((240, CRUISER));
        }
        if !f.control {
            out.push((237, CONTROL));
        } else if f.robots < WAVE + 4 {
            out.push((if f.robots < WAVE { 235 } else { 229 }, ROBOT));
        }
        if f.robots >= WAVE / 2 && f.commandos < SWIMMERS {
            out.push((236, COMMANDO));
        }
        if f.blind && !f.eye {
            out.push((243, EYE));
        }
    }
    // The square law asks for one full wave before the next arm is begun. Only
    // an enemy at sea changes the order.
    if held && (f.robots >= WAVE || f.met || f.foes > 0 || !f.control) {
        if f.destroyers < 2 {
            out.push((234, DESTROYER));
        }
        if f.carriers < 4 {
            out.push((233, CARRIER));
        }
        if !f.eye && (f.carriers > 0 || f.robots >= 8) {
            // Without fog one look is enough: from then on every house and
            // every tank over there is known, and the decks have targets.
            out.push((236, EYE));
        }
        if f.dolphins < 12 {
            out.push((228, DOLPHIN));
        }
    }
    // Idle money sinks no ship, above all when no yard is left to build with.
    if f.rich && f.dolphins < 24 {
        out.push((226, DOLPHIN));
    }
    out
}

/// Whether the seats are parted by water and the chain is the plan.
pub(crate) fn active(t: &Turn) -> bool {
    t.policy.knobs.on("sea-chain")
        && t.policy.maritime()
        && !t.policy.megawealth()
        && (t.intel.directive.opening == Opening::Island || t.intel.directive.operation.cut_off())
}

/// The first minutes against a house that the engine runs. It guards its island
/// with a few soldiers until it reaches coils, and it hardly ever sails, so
/// neither yard nor lab is needed before the first robots cross.
pub(crate) fn rush(t: &Turn) -> bool {
    t.policy.knobs.on("robot-rush")
        && t.policy.knobs.on("robot-tanks")
        && (t.w.frame < RUSH || t.w.frame < 2 * RUSH && abroad(t) >= 3)
        && active(t)
        && engine::mechanical(t)
}

/// Robots beyond the home island. While they fight, more of them follow.
fn abroad(t: &Turn) -> usize {
    t.w.units
        .iter()
        .filter(|u| u.code == ROBOT && u.pos.d(t.w.home) > 24 * 24)
        .count()
}

/// The same minutes with commandos along. One plant turns out robots more
/// slowly than the purse could pay for them, and what is left buys a radar and
/// the men who bring the houses down.
fn raid(t: &Turn) -> bool {
    rush(t) && t.policy.knobs.on("seal-raid") && t.policy.knobs.on("sea-commandos")
}

fn missing(t: &Turn) -> Option<Kind> {
    let steps = if raid(t) {
        &RAID[..]
    } else if rush(t) {
        &CHAIN[..4]
    } else {
        &CHAIN[..]
    };
    steps.iter().copied().find(|&k| {
        if k == Kind::Dock {
            t.w.count(crate::knowledge::PORT_CODES) == 0 && sites(t) != Some(0)
        } else {
            count_kind(t.w, t.book, k) == 0
        }
    })
}

/// Cells where a yard could stand right now, if the referee tells them.
fn sites(t: &Turn) -> Option<usize> {
    let rows = t.w.view["placeable"].as_array()?;
    let listed = rows
        .iter()
        .find(|r| crate::knowledge::PORT_CODES.contains(&text(r, "type")))
        .map_or(0, |r| r["keys"].as_array().map_or(0, Vec::len));
    let offered = t
        .w
        .offers
        .iter()
        .filter(|a| a["kind"] == "place" && crate::knowledge::PORT_CODES.contains(&text(a, "type")))
        .count();
    Some(listed.max(offered))
}

/// The open water that a base without a yard should grow to.
pub(super) fn shore(t: &Turn) -> Option<Cell> {
    if !active(t) || rush(t) || t.w.count(crate::knowledge::PORT_CODES) > 0 || sites(t) != Some(0) {
        return None;
    }
    let home = t.w.home;
    (-32..=32)
        .flat_map(|x| (-32..=32).map(move |y| Cell(home.0 + x, home.1 + y)))
        .filter(|&c| (0..4).all(|x| (0..4).all(|y| water(t.map, Cell(c.0 + x, c.1 + y)))))
        .min_by_key(|&c| (c.d(home), c))
}

/// A yard needs its whole site in view. This is the bank closest to home from
/// which a soldier would uncover more of the water.
pub(crate) fn lookout(t: &Turn) -> Option<Cell> {
    if !active(t) || t.w.count(crate::knowledge::PORT_CODES) > 0 {
        return None;
    }
    let home = t.w.home;
    let hidden = |c: Cell| {
        t.map.in_playfield(c) && t.map.surface(c).is_some_and(|(_, _, land)| land.is_none())
    };
    let near =
        |c: Cell, r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |y| Cell(c.0 + x, c.1 + y)));
    let mut wet = near(home, REACH)
        .filter(|&c| water(t.map, c))
        .collect::<Vec<_>>();
    wet.sort_unstable_by_key(|&c| (c.d(home), c));
    wet.into_iter()
        .filter(|&c| near(c, 4).filter(|&q| hidden(q)).count() >= 12)
        .find_map(|c| {
            near(c, 3)
                .filter(|&q| !water(t.map, q) && t.map.land_reachable(q))
                .min_by_key(|&q| (q.d(c), q))
        })
}

/// A finished yard without a site blocks the lane of every other building.
pub(super) fn release<'a>(t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
    if !active(t) || sites(t) != Some(0) {
        return;
    }
    let stuck = list(t.w.view, "production")
        .iter()
        .any(|q| q["state"] == "ready" && crate::knowledge::PORT_CODES.contains(&text(q, "type")));
    if stuck
        && let Some(x) = t.w.offers.iter().find(|x| {
            x["kind"] == "cancel" && crate::knowledge::PORT_CODES.contains(&text(x, "type"))
        })
    {
        out.push((251, Offered(x)));
        a.events.push("harbour_release");
    }
}

/// The naval mode knows neither jets nor superweapons.
fn wings(t: &Turn) -> bool {
    t.policy.mode != crate::options::MatchMode::NavalWar
}

fn fleet(t: &Turn) -> Fleet {
    let n = |code: &str| t.w.count(&[code]);
    Fleet {
        dolphins: n(DOLPHIN),
        destroyers: n(DESTROYER),
        carriers: n(CARRIER),
        cruisers: n(CRUISER),
        robots: n(ROBOT),
        control: n(CONTROL) > 0,
        lab: count_kind(t.w, t.book, Kind::Lab) > 0,
        foes: t
            .intel
            .knowledge
            .contacts
            .iter()
            .filter(|c| {
                !c.fixed
                    && t.w.frame.saturating_sub(c.seen) < 3600
                    && t.book.get(&c.code, &c.category, 0, None).naval
            })
            .count(),
        rich: t.w.cash.is_some_and(|c| c >= 3500),
        boxes: n(PILLBOX),
        cannons: if t.policy.knobs.on("shore-cannon") {
            n(CANNON)
        } else {
            usize::MAX
        },
        commandos: if t.policy.knobs.on("sea-commandos") {
            t.w.count(crate::airsea::landing::COMMANDOS)
        } else {
            usize::MAX
        },
        siege: if t.policy.knobs.on("jet-hunt") && wings(t) {
            t.intel
                .knowledge
                .contacts
                .iter()
                .filter(|c| {
                    !c.fixed
                        && t.w.frame.saturating_sub(c.seen) < 3600
                        && crate::knowledge::SEA_CAPITAL_CODES.contains(&c.code.as_str())
                })
                .count()
        } else {
            0
        },
        jets: n(JET),
        storm: t.policy.knobs.on("sea-storm") && t.policy.superweapons && wings(t) && n(STORM) == 0,
        blind: n(ROBOT) >= WAVE
            && t.w.frame > 15_000
            && !t.intel.knowledge.contacts.iter().any(|c| c.fixed),
        met: t
            .intel
            .knowledge
            .contacts
            .iter()
            .any(|c| c.fixed && c.cell.d(t.w.home) > 1600),
        boats: landed(t)
            || t.intel.knowledge.contacts.iter().any(|c| {
                crate::airsea::TRANSPORT.contains(&c.code.as_str())
                    && t.w.frame.saturating_sub(c.seen) < 3600
            }),
        horde: !engine::mechanical(t) && engine::drills(list(t.w.view, "players")),
        eye: !t.policy.knobs.on("sea-eye") || n(EYE) > 0,
        sky: t
            .intel
            .targets
            .iter()
            // The plane of a destroyer is the only thing that hits a dolphin.
            .any(|e| e.enemy && (e.stats.air || e.stats.aircraft) && e.stats.primary.base > 0),
    }
}

/// The next step of the chain and the ships the purse should wait for.
pub(super) fn requests(t: &Turn, m: &Investment) -> Vec<(u8, String)> {
    if !active(t) || m.selling {
        return vec![];
    }
    let mut out: Vec<(u8, String)> = vec![];
    if let Some(kind) = missing(t) {
        let codes = kind_codes(t.book, kind);
        let codes = codes
            .iter()
            .copied()
            .filter(|c| (kind == Kind::Dock) == crate::knowledge::PORT_CODES.contains(c));
        for code in codes {
            let drain = (-t.book.get(code, "building", 0, None).power).max(0);
            if t.w.surplus.is_some_and(|s| s < drain) && kind != Kind::Power {
                out.extend(
                    kind_codes(t.book, Kind::Power)
                        .iter()
                        .map(|c| (246, (*c).to_owned())),
                );
            }
            out.push((243, code.to_owned()));
        }
    }
    if t.policy.knobs.on("dolphins") {
        let f = fleet(t);
        if rush(t) {
            if raid(t) && f.commandos < SWIMMERS {
                out.push((242, COMMANDO.to_owned()));
            }
            if count_kind(t.w, t.book, Kind::Factory) > 0 {
                out.push(if f.control {
                    (243, ROBOT.to_owned())
                } else {
                    (243, CONTROL.to_owned())
                });
            }
            return out;
        }
        if f.storm && t.w.surplus.is_some_and(|s| s < 200) && f.dolphins >= pack(f.foes) {
            out.extend(
                kind_codes(t.book, Kind::Power)
                    .iter()
                    .map(|c| (243, (*c).to_owned())),
            );
        }
        out.extend(
            wishes(f)
                .into_iter()
                .filter(|(_, c)| ![ROBOT, CONTROL].contains(c) || t.policy.knobs.on("robot-tanks"))
                .filter(|(_, c)| ![CARRIER, EYE].contains(c) || t.policy.knobs.on("sea-decks"))
                .map(|(p, c)| (p, c.to_owned())),
        );
    }
    out
}

/// Credits that lie on the home island. Nothing grows back fast enough, so
/// this is what the whole game is paid with.
fn stock(t: &Turn) -> i64 {
    list(t.w.view, "terrain")
        .iter()
        .filter(|c| c["kind"] == 5)
        .filter(|c| Cell::at(c).is_some_and(|p| p.d(t.w.home) <= FIELD * FIELD))
        .filter_map(|c| c["ore"].as_i64())
        .sum()
}

/// Workers that the field feeds until they have earned their price twice.
fn crew(stock: i64) -> usize {
    (stock / 6_000).clamp(2, 6) as usize
}

fn docks(stock: i64) -> usize {
    match stock {
        ..=9_999 => 1,
        10_000..=39_999 => 2,
        _ => 3,
    }
}

/// Whether armed enemies stand on our ground. Cars on the bank do not stop
/// ships, so a raid from the water leaves the plan as it is.
fn landed(t: &Turn) -> bool {
    t.intel.targets.iter().any(|e| {
        e.enemy
            && !e.stats.naval
            && !e.stats.air
            && !e.stats.aircraft
            && e.stats.primary.base > 0
            && !t.book.facts(e.object.code).is_building
            && t.w.bases.iter().any(|b| b.pos.d(e.center()) <= 15 * 15)
    })
}

/// How urgent a credit of this item is while the purse covers only a part.
pub(super) fn weight(t: &Turn, m: &Investment, code: &str) -> Option<i32> {
    if rush(t) && [ROBOT, CONTROL].contains(&code) {
        return Some(9);
    }
    active(t).then(|| {
        rank(
            code,
            t.book.kind(code),
            t.book.has_role(code, Role::Miner),
            m.active,
            fleet(t),
        )
    })?
}

fn rank(code: &str, kind: Kind, miner: bool, workers: usize, f: Fleet) -> Option<i32> {
    let held = f.dolphins >= pack(f.foes);
    Some(match code {
        DOLPHIN if f.foes > 0 && !held || f.dolphins < 2 => 9,
        DOLPHIN if !held => 5,
        CRUISER => 7,
        PILLBOX if f.boxes < boxes(f) => 9,
        COMMANDO if (f.horde || f.boats) && f.commandos == 0 => 9,
        COMMANDO => 5,
        EYE if f.blind => 9,
        JET if f.siege > 0 => 9,
        CANNON => 8,
        EYE | STORM => 6,
        DESTROYER if f.foes > 0 && !f.lab => 7,
        CONTROL => 6,
        CARRIER => 5,
        ROBOT => 4,
        _ if miner => match workers {
            0..=2 => 8,
            3 | 4 => 6,
            _ => 3,
        },
        _ if CHAIN.contains(&kind) && (kind != Kind::Refinery || workers == 0) => 8,
        _ if kind == Kind::Refinery => 5,
        _ if kind == Kind::Defense => 1,
        _ => return None,
    })
}

/// What the fleet cannot do without, even when the ore is gone.
pub(super) fn vital(t: &Turn, kind: Kind) -> bool {
    active(t) && matches!(kind, Kind::Radar | Kind::Lab | Kind::Dock)
}

/// Whether the island can afford this now. An enemy ashore lifts the rule.
pub(super) fn keeps(t: &Turn, m: &Investment, code: &str) -> bool {
    if !active(t) {
        return true;
    }
    // They cannot cross, and three are enough against planes.
    if crate::airsea::FERRY_SUPPORT.contains(&code) && t.w.count(crate::airsea::FERRY_SUPPORT) >= 3
    {
        return false;
    }
    if m.imminent && landed(t) {
        return true;
    }
    if rush(t) {
        let kind = t.book.kind(code);
        let have = |k| count_kind(t.w, t.book, k);
        return code == ROBOT
            || code == CONTROL
            || kind == Kind::Power
            || code == COMMANDO && raid(t) && fleet(t).commandos < SWIMMERS
            || (CHAIN[..4].contains(&kind) || raid(t) && RAID.contains(&kind)) && have(kind) == 0
            || t.book.has_role(code, Role::Miner) && m.active < 2
            || SCOUT.contains(&code) && t.w.count(SCOUT) == 0
            || t.book.role(code) == Role::Mcv;
    }
    let early = missing(t).is_some();
    let n = |codes: &[&str]| t.w.count(codes);
    let facts = t.book.facts(code);
    let kind = t.book.kind(code);
    if t.book.has_role(code, Role::Engineer) || t.book.role(code) == Role::Mcv {
        return true;
    }
    if t.book.has_role(code, Role::Miner) {
        // One more worker pays for the chain, the others follow the lab.
        let rich = t.w.cash.is_some_and(|c| c >= 4_500);
        return m.active < if early && !rich { 3 } else { crew(stock(t)) };
    }
    if facts.is_building {
        return match kind {
            Kind::Power => true,
            Kind::Dock => true,
            Kind::Refinery => {
                let have = count_kind(t.w, t.book, kind);
                have == 0 || !early && have < docks(stock(t))
            }
            Kind::Factory => !early || count_kind(t.w, t.book, kind) == 0,
            Kind::Barracks | Kind::Radar | Kind::Lab => count_kind(t.w, t.book, kind) == 0,
            // Nobody walks up to a bunker here. Idle money may still build one.
            Kind::Defense if code == PILLBOX => {
                let f = fleet(t);
                !early && (f.boats || f.horde) || t.w.cash.is_some_and(|c| c > 3000)
            }
            Kind::Defense if code == CANNON => {
                let f = fleet(t);
                !early && f.cannons == 0 && (f.foes > 0 || f.boats)
            }
            Kind::Defense => !early && (fleet(t).sky || t.w.cash.is_some_and(|c| c > 3000)),
            _ => !early,
        };
    }
    if SCOUT.contains(&code) {
        return n(SCOUT) == 0;
    }
    let s = t.book.get(code, "", 0, None);
    if s.naval {
        return !crate::airsea::TRANSPORT.contains(&code) || !early && n(&[ROBOT]) == 0;
    }
    if code == ROBOT || s.air || s.aircraft {
        return !early || code == JET && fleet(t).siege > 0;
    }
    if crate::airsea::landing::COMMANDOS.contains(&code) {
        let f = fleet(t);
        return f.commandos
            < if early {
                usize::from(f.horde || f.boats)
            } else {
                SWIMMERS
            };
    }
    // Soldiers and cars that cannot cross only watch the shore.
    if facts.lane == crate::rules::Lane::Infantry {
        return n(crate::knowledge::BASIC_INFANTRY_CODES) < if early { 2 } else { 6 };
    }
    !early
        && fleet(t).sky
        && n(crate::airsea::FERRY_SUPPORT) < 2
        && crate::airsea::FERRY_SUPPORT.contains(&code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picks(f: Fleet) -> Vec<&'static str> {
        wishes(f).into_iter().map(|x| x.1).collect()
    }

    #[test]
    fn nothing_sails_before_the_lab_unless_money_is_left_over() {
        assert!(picks(Fleet::default()).is_empty());
        let raid = Fleet {
            foes: 1,
            ..Default::default()
        };
        assert!(picks(raid).is_empty(), "the lab comes first");
        let raid = Fleet { rich: true, ..raid };
        assert_eq!(picks(raid), [DESTROYER]);
        let answered = Fleet {
            destroyers: 2,
            ..raid
        };
        assert!(picks(answered).is_empty());
    }

    #[test]
    fn dolphins_come_first_and_robots_follow_the_first_pair() {
        let lab = Fleet {
            lab: true,
            ..Default::default()
        };
        assert_eq!(picks(lab), [DOLPHIN]);
        let pair = Fleet { dolphins: 2, ..lab };
        assert_eq!(picks(pair), [DOLPHIN, CONTROL]);
        let steered = Fleet {
            control: true,
            ..pair
        };
        assert_eq!(picks(steered), [DOLPHIN, ROBOT]);
    }

    #[test]
    fn the_pack_outnumbers_the_ships_seen() {
        assert_eq!(pack(0), 4);
        assert_eq!(pack(4), 10);
        assert_eq!(pack(100), 12);
        // The guns that reach the shore wait until the water is held.
        let f = Fleet {
            lab: true,
            control: true,
            dolphins: 4,
            robots: WAVE + 4,
            cannons: 1,
            commandos: SWIMMERS,
            ..Default::default()
        };
        assert_eq!(picks(f), [DESTROYER, CARRIER, EYE, DOLPHIN]);
        assert_eq!(picks(Fleet { storm: true, ..f })[0], STORM);
        assert!(!picks(Fleet { eye: true, ..f }).contains(&EYE));
        assert_eq!(picks(Fleet { foes: 2, ..f }), [DOLPHIN]);
    }

    #[test]
    fn one_full_wave_comes_before_the_next_arm() {
        let f = Fleet {
            lab: true,
            control: true,
            dolphins: 4,
            robots: WAVE - 1,
            ..Default::default()
        };
        assert_eq!(picks(f)[0], ROBOT);
        assert!(!picks(f).contains(&CARRIER));
        assert!(picks(Fleet { met: true, ..f }).contains(&CARRIER));
        let naval = Fleet {
            foes: 1,
            dolphins: 6,
            ..f
        };
        assert!(picks(naval).contains(&CARRIER));
        assert!(picks(naval).contains(&CANNON));
        assert!(
            !picks(Fleet {
                cannons: 1,
                ..naval
            })
            .contains(&CANNON)
        );
    }

    #[test]
    fn a_thin_purse_pays_for_guards_then_workers_then_the_pack() {
        let r = |code, miner, workers, f| rank(code, Kind::Other, miner, workers, f).unwrap();
        let calm = Fleet {
            lab: true,
            ..Default::default()
        };
        assert!(r(DOLPHIN, false, 3, calm) > r("CMIN", true, 3, calm));
        let guarded = Fleet {
            dolphins: 2,
            ..calm
        };
        assert!(r(DOLPHIN, false, 3, guarded) < r("CMIN", true, 3, guarded));
        assert!(r(DOLPHIN, false, 5, guarded) > r("CMIN", true, 5, guarded));
        let raided = Fleet { foes: 2, ..guarded };
        assert!(r(DOLPHIN, false, 1, raided) > r("CMIN", true, 1, raided));
        assert_eq!(rank("E1", Kind::Other, false, 3, calm), None);
    }

    #[test]
    fn soldiers_from_the_sea_meet_pillboxes() {
        let f = Fleet {
            lab: true,
            dolphins: 2,
            ..Default::default()
        };
        assert!(!picks(f).contains(&PILLBOX), "nobody can come");
        let horde = Fleet { horde: true, ..f };
        assert_eq!(picks(horde)[..3], [COMMANDO, DOLPHIN, PILLBOX]);
        let early = Fleet {
            horde: true,
            ..Default::default()
        };
        assert_eq!(picks(early), [COMMANDO], "it needs no lab");
        let ready = Fleet {
            commandos: 1,
            ..early
        };
        assert!(picks(ready).is_empty(), "one is enough at home");
        assert!(!picks(Fleet { boxes: 3, ..horde }).contains(&PILLBOX));
        let seen = Fleet {
            boxes: 3,
            boats: true,
            ..horde
        };
        assert!(picks(seen).contains(&PILLBOX));
        assert!(!picks(seen).contains(&CANNON), "cheap guns come first");
        let safe = Fleet { boxes: 4, ..seen };
        assert!(!picks(safe).contains(&PILLBOX));
        assert!(picks(safe).contains(&CANNON));
    }

    #[test]
    fn a_small_field_feeds_a_small_crew() {
        assert_eq!((crew(0), docks(0)), (2, 1));
        assert_eq!((crew(24_000), docks(24_000)), (4, 2));
        assert_eq!((crew(39_000), docks(39_000)), (6, 2));
        assert_eq!((crew(900_000), docks(900_000)), (6, 3));
    }

    #[test]
    fn siege_ships_call_for_jets_even_before_the_lab() {
        let f = Fleet {
            siege: 1,
            ..Default::default()
        };
        assert_eq!(picks(f), [JET]);
        assert!(picks(Fleet { jets: 6, ..f }).is_empty());
        assert!(
            !picks(Fleet {
                siege: 2,
                jets: 6,
                ..f
            })
            .is_empty()
        );
        assert!(!picks(Fleet { siege: 0, ..f }).contains(&JET));
    }

    #[test]
    fn enemy_planes_ask_for_one_cruiser() {
        let f = Fleet {
            lab: true,
            sky: true,
            dolphins: 1,
            ..Default::default()
        };
        assert_eq!(picks(f), [DOLPHIN], "the first pair comes before it");
        let pair = Fleet { dolphins: 2, ..f };
        assert!(picks(pair).contains(&CRUISER));
        assert!(
            !picks(Fleet {
                cruisers: 1,
                ..pair
            })
            .contains(&CRUISER)
        );
    }
}
