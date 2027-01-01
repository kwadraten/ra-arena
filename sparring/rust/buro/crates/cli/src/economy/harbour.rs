//! Seats parted by water. Nobody walks across, so early soldiers are idle
//! money, and the side that holds the water chooses where the game is played.
//! The purse goes into one chain up to the lab first, then into the ships.
use super::*;
use crate::{airsea::water, combat::Activity, investment::Investment};
use serde_json::Value;

#[cfg(test)]
use crate::campaign::Opening;
use crate::campaign::island::directs_fleet;
pub(super) use crate::campaign::island::{Doctrine, active, doctrine};
mod industry;
mod shore;
pub(super) use shore::Shore;
pub(crate) use shore::ShoreCover;
pub(crate) mod soviet;

pub(super) fn purchases(
    t: &Turn,
    m: &Investment,
    report: &Assessment,
) -> Option<nominations::Procurement> {
    let mut bids = match doctrine(t) {
        Doctrine::Soviet => soviet::procurement(t, fetches(t, report), report),
        Doctrine::Yuri => yuri::procurement(t, m, report),
        Doctrine::Standard => return None,
    };
    if let Some(watch) = report.shore(t).watch {
        watch.nominate(&mut bids);
    }
    industry::permit(t, m, report, &mut bids);
    Some(bids)
}

/// An active war factory cannot be selected again. A recently finished
/// factory can be awaiting activation, so require every possible exit
/// to lead to useful work for the proposed unit.
fn served(t: &Turn, factory: &str, useful: impl FnMut(&Object) -> bool) -> bool {
    let mut exits =
        t.w.bases
            .iter()
            .filter(|b| b.code == factory && !b.can("primary_factory"))
            .peekable();
    exits.peek().is_some() && exits.all(useful)
}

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
/// Dug in, it hits a tank from eight cells with full damage. The gun of a
/// Tesla tank reaches four, and three of these cost as much as one of those.
const HUNTER: &str = "GGI";
/// It needs no ore and no boat, and it strikes again every ten minutes. On an
/// island that runs dry it is the only weapon that never ends.
const STORM: &str = "GAWEAT";
const CANNON: &str = "GTGCAN";
const SAM: &str = "NASAM";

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
pub(super) struct Fleet {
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
    /// Yard and lab are gone for good.
    remnant: bool,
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
    /// Too many guns over there for a landing.
    fort: bool,
    /// Finish ashore or build a landing while the shipyard is unsafe.
    landing_priority: bool,
    /// Commandos are kept for the moments in which they pay.
    thrifty: bool,
    /// A lost control centre comes back before anything else.
    wakes: bool,
    /// A landing was thrown back by an army that robots cannot beat.
    beaten: bool,
    /// Missile sites at home.
    sams: usize,
    /// Dolphins shell the shore. For the price of one carrier four of them do
    /// eight times its damage, and no flak stops them.
    shells: bool,
    /// All robots stop when their only control centre falls, and that is what
    /// a siege ship aims at first.
    spare: bool,
    /// Missiles or planes from the sea hit the base. The cruiser and the
    /// battery shoot them down.
    besieged: bool,
    /// Submarines are about, and the pack is all that stops them.
    first: bool,
    /// Those of the enemy ships that sail on the surface.
    hulls: usize,
    /// More money lies around than the lanes can take.
    idle: bool,
    /// A full purse buys carriers beyond the usual four.
    more: bool,
    yards: usize,
    /// Riflemen that wait on the other shore.
    crowd: usize,
    tanya: bool,
    /// Soldiers stand beside every derrick that is left.
    guarded: bool,
    /// Robots are missing for a raid on a shore that has not beaten one yet.
    raid: bool,
    /// Fewer workers than the field feeds, and the lab stands.
    thin: bool,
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

/// First frame in which a silent sea means an empty one, and the frames without
/// an enemy ship after which a lone boat may sail.
const LULL: (u32, u32) = (10_000, 900);
/// Frame in which a home island runs out of ore.
const SPENT: u32 = 26_000;
/// Frames up to which the first trip may be ordered, and may still leave. The
/// first submarines come at about ten thousand.
const DAWN: (u32, u32) = (7_000, 9_000);
/// First frame, and the ore left at home, from which on a derrick comes first.
/// With two thousand left it was too late: the boat alone took twelve thousand
/// frames to pay, and the fourth derrick stood when the match was over.
const POOR: (u32, i64) = (12_000, 8_000);
/// What a credit for the boat is worth then. Everything else trickles away one
/// tank at a time.
const RESCUE: i32 = 20;
/// Cells around the beach and the derrick that have to be free of ships.
const CLEAR: i32 = 20;
/// Last frame in which a new derrick still pays for its boat.
const FETCH: u32 = 45_000;

/// Ships that block the slip while submarines are about.
const BIG: [&str; 3] = [CARRIER, DESTROYER, CRUISER];

/// Carriers whose planes take down a coil in one wave.
const DECKS: usize = 6;

/// Dolphins that open a fort from the water.
const SHELLS: usize = 12;

/// Robots that are worth a second control centre.
const SQUAD: usize = 4;

/// Fixed guns that make a shore a fort.
const FORT: usize = 5;
/// What one coil or prism tower takes from robots in a hundred frames.
const COIL: i32 = 220;

/// Latest start of a quick crossing.
const RUSH: u32 = 10_000;

/// Frame by which the workers have seen the whole field.
const CHARTED: u32 = 10_000;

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

/// Robots that meet the ships on the surface. One of them is a match for a
/// destroyer at little more than half its price, and it needs no lab.
fn guard(hulls: usize) -> usize {
    (hulls * 3).div_ceil(2).min(8)
}

/// Ships that only the dolphins can answer.
fn deep(f: Fleet) -> usize {
    f.foes - f.hulls.min(f.foes)
}

/// Dolphins that the water calls for now.
fn need(f: Fleet) -> usize {
    pack(deep(f))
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

impl Assessment {
    fn fleet(&self, t: &Turn) -> Fleet {
        *self.fleet.get_or_init(|| fleet(t, self.shore(t)))
    }

    /// Riflemen that the next landing has to reckon with.
    pub(crate) fn crowd(&self, t: &Turn) -> usize {
        self.fleet(t).crowd
    }
}

/// Riflemen to expect. Where the country drills conscripts, the first wave of
/// thirteen robots met twenty-eight of them and was gone in a thousand frames.
/// Until somebody has counted them, half of that is a fair guess.
///
/// The guess only matters for a landing. Before the second refinery and the
/// robot control stand it bought three commandos and Tanya against a rival who
/// built submarines, and the refinery came three thousand frames late.
fn expected(seen: usize, horde: bool, lands: bool) -> usize {
    seen.max(if horde && lands { 14 } else { 0 })
}

/// Commandos for the next landing. One of them drops a rifleman every ten
/// frames, and a robot needs almost five hundred for the same.
fn squad(crowd: usize) -> usize {
    SWIMMERS + (crowd.saturating_sub(4) / 4).min(4)
}
const TANYA: &str = "TANY";
/// Commandos who guard the beach at home. Two of them empty a boat.
const GUARDS: usize = 2;

/// Robots that stand still are worth waking from this number on.
const SLEEPERS: usize = 3;

/// Whether a group of robots stands still because their centre is gone. Nine of
/// them once lay on the water for two thousand frames beside the ship that was
/// burning the base down, while the centre waited for money that went into jets.
fn asleep(f: Fleet) -> bool {
    f.wakes && !f.control && f.robots >= SLEEPERS
}

/// Whether more commandos than the guards are of use. In one match forty-two of
/// them, the price of twenty-one carriers, went in small groups to an island
/// with ninety riflemen. They are worth their price in front of a full group
/// of robots, and not on a shore that has thrown such a group back.
fn raids(f: Fleet) -> bool {
    !f.thrifty || f.robots >= WAVE / 2 && !f.beaten
}

/// How urgent the only refinery is. Nothing else may touch the purse.
const LIFELINE: i32 = 99;
/// The next refinery brings a worker along. It costs less than two robots per
/// credit of weight, and more than the dolphins and guns that are missing.
const DOCK: i32 = 15;
/// A site that stops missiles. Without it every house falls within 200 frames.
const ROOF: i32 = 10;

/// Dolphins that screen a larger fleet, and how many carriers it may have.
const SCREEN: usize = 8;
const FLOTILLA: usize = 10;

/// Credits from which a second war factory is worth its price here.
const WORKS: i32 = 4_000;

/// Riflemen that beat a full group of robots.
const TIDE: usize = 20;

/// Credits that no line of production is waiting for.
const IDLE: i32 = 2_200;
/// Robots that a full purse gathers before the next crossing.
const HOST: usize = 30;
const YARD: &str = "GAYARD";

/// Whether the purse saves for decks. Robots that land under such guns are lost,
/// and three of them cost as much as a carrier.
fn saves(f: Fleet) -> bool {
    f.fort
        && !f.remnant
        && if f.shells {
            f.dolphins < SHELLS
        } else {
            f.carriers < decks(f)
        }
}

/// Decks that come before the next robots. Wave after wave of robots died among
/// ninety riflemen and sixteen tanks, while three carriers took the base apart
/// behind them. Only houses count in the end, so whoever was thrown back once
/// finishes the decks first.
fn decks(f: Fleet) -> usize {
    if f.beaten { DECKS } else { 3 }
}

/// What the factories that still stand can do without yard and lab.
fn remnant(f: Fleet, out: &mut Vec<(u8, &'static str)>) {
    let crowded = f.crowd >= crate::airsea::landing::CROWD;
    if f.commandos < squad(f.crowd) {
        out.push((if crowded { 238 } else { 234 }, COMMANDO));
    }
    if f.control && f.robots < HOST {
        out.push((235, ROBOT));
    }
    if f.foes > 0 && f.destroyers < 4 {
        out.push((233, DESTROYER));
    }
}

/// Wishes in falling priority. The purse is shared, so the order decides.
fn wishes(f: Fleet) -> Vec<(u8, &'static str)> {
    let mut out = vec![];
    if asleep(f) {
        out.push((250, CONTROL));
    }
    if f.spare {
        out.push((244, CONTROL));
    }
    // The last houses stand behind guns, and guns kill men.
    if f.landing_priority {
        out.push((245, if f.control { ROBOT } else { CONTROL }));
        return out;
    }
    // One of them stops a whole boat load, and it needs no lab.
    if f.commandos < usize::from(f.horde || f.boats) {
        out.push((244, COMMANDO));
    }
    if f.robots < guard(f.hulls) {
        out.push((244, if f.control { ROBOT } else { CONTROL }));
    }
    // Nothing on such a ship shoots at the sky, and jets need no lab.
    if f.siege > 0 && f.jets < (3 + 3 * f.siege).min(12) {
        out.push((244, JET));
    }
    if !f.lab {
        // Two dolphins cost one destroyer and sink it. Only money that the lab
        // does not need buys a stopgap against ships at the door.
        if deep(f) > 0 && f.destroyers < 2 && f.rich {
            out.push((239, DESTROYER));
        }
        if f.remnant {
            remnant(f, &mut out);
        }
        return out;
    }
    let held = f.dolphins >= need(f);
    if !held {
        // Nothing else on the list reaches a submarine.
        out.push((if f.first { 243 } else { 239 }, DOLPHIN));
    }
    let boxes = boxes(f);
    // The gun outranges a destroyer by seven cells, and its shell hits a whole
    // boat load at once.
    if f.dolphins >= 2
        && f.boxes >= boxes
        && f.cannons < usize::from(f.foes > 0 || f.boats)
        && (held || !f.first)
    {
        out.push((241, CANNON));
    }
    if f.dolphins >= 2 && f.boxes < boxes {
        out.push((240, PILLBOX));
    }
    // Every wave that lands under such guns is lost, so the decks go first.
    if held && f.fort && f.shells && f.dolphins < SHELLS {
        out.push((238, DOLPHIN));
    } else if held && f.fort && f.carriers < DECKS {
        // Two more follow the first wave of robots.
        let first = f.carriers < 4.max(decks(f));
        out.push((if first { 238 } else { 232 }, CARRIER));
    }
    if held && f.fort && f.carriers >= 2 && !f.eye {
        out.push((239, EYE));
    }
    if held && f.storm {
        out.push((242, STORM));
    }
    if f.dolphins >= 2 {
        if f.sky && f.cruisers < 1 {
            // The queue serves its head first, and two dolphins cost less.
            out.push((240, CRUISER));
        }
        if f.sky && (f.fort || f.besieged) && f.sams < 1 {
            out.push((241, SAM));
        }
        if !f.control && (!saves(f) || f.idle) {
            out.push((237, CONTROL));
        }
        if f.raid && f.control {
            out.push((242, ROBOT));
        }
        // One yard builds a carrier in twelve hundred frames. Money that is left
        // over meanwhile does not have to wait for it.
        let spares = f.idle && f.robots < HOST;
        if f.control && (!saves(f) && f.robots < WAVE + 4 || spares) {
            out.push((if f.robots < WAVE { 235 } else { 229 }, ROBOT));
        }
        let crowded = f.crowd >= crate::airsea::landing::CROWD;
        let pair = if f.guarded {
            crate::airsea::swimmers::PAIR
        } else {
            0
        };
        let men = if raids(f) {
            squad(f.crowd)
        } else {
            GUARDS + pair
        };
        if (crowded || f.guarded || f.robots >= WAVE / 2) && f.commandos < men {
            out.push((if crowded { 238 } else { 236 }, COMMANDO));
        }
        if crowded && !f.tanya && raids(f) {
            out.push((237, TANYA));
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
    if f.idle && f.yards == 1 {
        out.push((234, YARD));
    }
    // Four of them against three flak towers only kept pace with the wrenches,
    // and fourteen thousand credits lay idle beside them.
    if f.more && f.dolphins >= SCREEN && f.carriers < FLOTILLA {
        out.push((227, CARRIER));
    }
    // Idle money sinks no ship, above all when no yard is left to build with.
    if f.rich && f.dolphins < 24 {
        out.push((226, DOLPHIN));
    }
    out
}

/// The island buyer can fund a robot wave only while its landing commander
/// can receive it. Existing robots are still free to defend the base.
fn leads_robots(t: &Turn) -> bool {
    t.policy.knobs.on("robot-tanks")
        && t.policy.knobs.on("specials")
        && t.policy.knobs.on("sea-landing")
        && directs_fleet(t)
        && doctrine(t) == Doctrine::Standard
}

/// A scout can license a crossing before there is a full production survey.
/// The rules of a restricted naval match may allow a probe in fog.
fn crosses(prior: bool, seen: Option<bool>, abroad: usize) -> bool {
    prior && abroad >= 3 || seen.unwrap_or(prior)
}

/// A safe landing already observed can bridge a gap in the production survey.
fn prior(t: &Turn) -> bool {
    t.policy.knobs.on("shore-prior") && engine::watched(t) == Some(true)
}

/// Commit early only to a lightly held shore. A fleet or a fort takes
/// priority over a new crossing.
pub(crate) fn rush(t: &Turn) -> bool {
    t.policy.knobs.on("robot-rush")
        && (t.w.frame < RUSH || t.w.frame < 2 * RUSH && abroad(t) >= 3)
        && leads_robots(t)
        && if engine::adaptive(t) {
            let bold = bold(t);
            let observed = bold && probes(t);
            // A column can still be far from home while it withdraws.
            // Fresh evidence of a defended shore supersedes its head count.
            if observed
                && t.intel.shore == Some(false)
                && t.intel.crowd >= crate::airsea::landing::CROWD
            {
                return false;
            }
            crosses(
                (bold || prior(t)) && !(t.policy.knobs.on("fort-siege") && guardians(t)),
                if observed {
                    engine::watched(t)
                } else if bold {
                    engine::inspected(t).map(engine::bare)
                } else {
                    engine::inspected(t).map(engine::exposed)
                },
                abroad(t),
            )
        } else {
            (bold(t) || prior(t)) && !(t.policy.knobs.on("fort-siege") && guardians(t))
        }
}

/// In the naval ruleset a Soviet factory has fewer ground counters.
pub(crate) fn bold(t: &Turn) -> bool {
    t.policy.knobs.on("hover-start") && !wings(t) && t.w.faces_soviets()
}

/// Robots beyond the home island. While they fight, more of them follow.
fn abroad(t: &Turn) -> usize {
    t.w.units
        .iter()
        .filter(|u| u.code == ROBOT && u.pos.d(t.w.home) > 24 * 24)
        .count()
}

/// Procurement and departure need the same production and execution rights.
fn crews(t: &Turn) -> bool {
    t.policy.knobs.on("seal-raid")
        && t.policy.knobs.on("sea-commandos")
        && t.policy.knobs.on("specials")
        && directs_fleet(t)
}

/// The observer can use production time to inspect the other bank.
/// Once a funded group is ready, keep it together.
pub(crate) fn probes(t: &Turn) -> bool {
    t.policy.knobs.on("hover-scout")
        && (!t.policy.knobs.on("mass-landing")
            || t.map.atlas.opposite.is_none_or(|goal| {
                count_kind(t.w, t.book, Kind::Oil) < 2
                    || crate::airsea::landing::early_look(t, goal)
            }))
}

/// Swimmers can support a crossing against a lightly guarded shore.
/// Keep their purchase tied to the actual right to send them.
fn raid(t: &Turn) -> bool {
    !bold(t) && crews(t) && rush(t)
}

fn recruits(t: &Turn, men: usize) -> bool {
    men < SWIMMERS && raid(t)
}

/// Observed anti-armor infantry with covering guns warrant bombardment.
fn guardians(t: &Turn) -> bool {
    t.intel
        .knowledge
        .enemies
        .values()
        .any(|p| p.guardians > 0 && p.ground_guns > 0)
}

/// Hit points that a gun takes from robots in a hundred frames. A coil takes
/// almost five times as much as a pillbox, so twelve pillboxes are no fortress.
fn bite(damage: i32, reload: i32, body: i32) -> i32 {
    damage.clamp(0, body.max(0)) * 100 / reload.max(1)
}

/// Whether the shore over there is too strong to land on. Decks strike from
/// twenty-five cells, four times as far as a pillbox.
fn fort(t: &Turn) -> bool {
    t.policy.knobs.on("fort-siege")
        && (guardians(t) || t.intel.repelled || {
            let guns = (t.intel.knowledge.contacts.iter())
                .filter(|c| c.fixed)
                .map(|c| t.book.get(&c.code, &c.category, 0, None))
                .filter(|s| s.primary.base > 0);
            if t.policy.knobs.on("fort-weight") {
                let robot = t.book.get(ROBOT, "vehicle", 0, None);
                let bites = guns.map(|s| {
                    let shot = s.hit(&robot);
                    bite(
                        shot.damage * i32::from(shot.burst.max(1)),
                        shot.reload,
                        robot.full,
                    )
                });
                bites.sum::<i32>() >= FORT as i32 * COIL
            } else {
                guns.count() >= FORT
            }
        })
}

/// Whether nothing can be placed any more. A lab that is gone stays gone then,
/// and waiting for it kept 5,000 credits idle for 20,000 frames.
fn stranded(t: &Turn) -> bool {
    t.policy.knobs.on("sea-remnant")
        && count_kind(t.w, t.book, Kind::ConYard) == 0
        && t.w.count(crate::knowledge::MCV_CODES) == 0
}

fn missing(t: &Turn) -> Option<Kind> {
    if stranded(t) {
        return None;
    }
    let steps = if raid(t) {
        &RAID[..]
    } else if rush(t) && !surplus(t) {
        &CHAIN[..4]
    } else {
        &CHAIN[..]
    };
    steps.iter().copied().find(|&k| {
        if k == Kind::Dock {
            t.w.count(crate::knowledge::PORT_CODES) == 0 && sites(t) != Some(0) && !hold_dock(t)
        } else {
            count_kind(t.w, t.book, k) == 0
        }
    })
}

/// Credits from which the yard goes on with the chain while the factory turns out
/// robots. One of them costs 600 and takes 500 frames, less than the ore brings
/// in. In both crossings that failed 2,500 credits had been lying idle, and the
/// first dolphin came after the first dreadnought.
const SURPLUS: i32 = 1_700;

/// Whether the early crossing leaves money over. What is begun is finished.
fn surplus(t: &Turn) -> bool {
    t.policy.knobs.on("rush-surplus")
        && bold(t)
        && t.w.count(&[CONTROL]) > 0
        && (t.w.cash.is_some_and(|c| c >= SURPLUS)
            || list(t.w.view, "production")
                .iter()
                .any(|q| CHAIN[4..].contains(&t.book.kind(text(q, "type")))))
}

/// Whether the next yard would only follow the last ones to the ground.
fn waits(t: &Turn) -> bool {
    t.policy.knobs.on("yard-patience") && t.intel.lurker.waits
}

fn sweeping(t: &Turn) -> bool {
    t.map.atlas.finale.is_some() && t.policy.knobs.on("last-storm")
}

/// The same decision governs the request, the queue veto and the budget.
/// While submarines wait at a sunken dock, the inland factory can still
/// send a wave. A failed landing leaves the purse free for a different plan.
fn landing_priority(t: &Turn) -> bool {
    let shelter = waits(t) && !t.intel.repelled && t.w.count(crate::knowledge::PORT_CODES) == 0;
    (sweeping(t) || shelter)
        && hover_factory(t)
        && t.w.count(&[ROBOT]) < WAVE
        && !(t.policy.knobs.on("oil-purse") && t.w.cash.is_some_and(|c| c >= 4_000))
}

/// A last crossing needs both a buyer and a landing commander.
pub(crate) fn hover_factory(t: &Turn) -> bool {
    leads_robots(t) && t.w.count(&["GAWEAP"]) > 0
}

/// A ship request may have come from another part of the economy.
fn hold_dock(t: &Turn) -> bool {
    waits(t) || landing_priority(t)
}

/// Cells where a yard could stand right now, if the referee tells them.
fn sites(t: &Turn) -> Option<usize> {
    let rows = t.w.view["placeable"].as_array()?;
    let listed = rows
        .iter()
        .find(|r| crate::knowledge::PORT_CODES.contains(&text(r, "type")))
        .map_or(0, |r| {
            list(r, "keys")
                .iter()
                .filter_map(buro_protocol::site)
                .count()
        });
    let offered = t
        .w
        .offers
        .iter()
        .filter(|a| a["kind"] == "place" && crate::knowledge::PORT_CODES.contains(&text(a, "type")))
        .count();
    Some(listed.max(offered))
}

/// Whether the island has no yard and knows no place for one.
pub(crate) fn grounded(t: &Turn) -> bool {
    active(t)
        && t.w.count(crate::knowledge::PORT_CODES) == 0
        && count_kind(t.w, t.book, Kind::Barracks) > 0
        && sites(t) == Some(0)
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

/// Cells around the last known place of a warship in which no yard is built.
const LURK: i32 = 18;
/// Frames for which a submarine that dived is taken to wait where it was.
const DIVED: u32 = 6_000;

/// Placement score, lower is better, for a yard next to a ship that lies in
/// wait. The one that sank the old yard sinks the new one as well: a game was
/// lost with four yards on the same beach while 5,000 credits lay idle.
fn ambush(way: i32) -> i32 {
    (LURK * LURK - way).max(0) * 8
}

pub(super) fn shelter(t: &Turn, code: &str, at: Cell) -> i32 {
    if !t.policy.knobs.on("yard-shelter") || !crate::knowledge::PORT_CODES.contains(&code) {
        return 0;
    }
    let ships = t.intel.knowledge.contacts.iter().filter(|c| {
        let s = t.book.get(&c.code, &c.category, 0, None);
        !c.fixed && s.naval && s.primary.base > 0 && t.w.frame.saturating_sub(c.seen) < DIVED
    });
    let ships = ships.map(|c| c.cell);
    let graves = t.intel.lurker.graves.iter().copied();
    let nearest = ships.chain(graves).map(|p| ambush(p.d(at))).max();
    nearest.unwrap_or(0)
}

/// A finished yard without a site blocks the lane of every other building.
pub(super) fn release<'a>(t: &Turn<'_, 'a>, m: &Investment, a: &mut Activity, out: &mut Plan<'a>) {
    if !active(t) {
        return;
    }
    let report = &a.assessment;
    if t.policy.knobs.on("slip-order")
        && let Some(x) = jam(t, m, report)
    {
        out.push((251, Offered(x)));
        a.events.push("harbour_reorder");
        return;
    }
    // The barracks and the factory serve their lists in the same way. Held
    // jets kept the engineers waiting for most of one match, and a held car
    // kept every robot from being built for twenty thousand frames.
    if t.policy.knobs.on("lane-order")
        && let Some(x) = ["infantry", "vehicle"]
            .iter()
            .chain(asleep(report.fleet(t)).then_some(&"building"))
            .find_map(|lane| held_up(t, m, report, lane))
    {
        out.push((251, Offered(x)));
        a.events.push("lane_reorder");
        return;
    }
    // Nothing else is offered while a held building fills its lane. A tower
    // for which nobody ever paid kept the pillboxes away for eight thousand
    // frames, while the first boats landed.
    if let Some(x) = ["defense", "building"]
        .iter()
        .find_map(|lane| idles(t, m, report, lane))
    {
        out.push((251, Offered(x)));
        a.events.push("yard_reorder");
        return;
    }
    // The yard builds one ship at a time. A carrier on the slip keeps five
    // dolphins waiting, and its price comes back in full.
    let f = report.fleet(t);
    // Without a lab nobody is waiting, and the next order is the same ship.
    if f.lab && f.first && f.dolphins < need(f) {
        let slow = list(t.w.view, "production")
            .iter()
            .find(|q| BIG.contains(&text(q, "type")) && yields(num(q, "progress").unwrap_or(100)));
        if let Some(q) = slow
            && let Some(x) =
                t.w.offers
                    .iter()
                    .find(|x| x["kind"] == "cancel" && x["type"] == q["type"])
        {
            out.push((251, Offered(x)));
            a.events.push("harbour_switch");
            return;
        }
    }
    if sites(t) != Some(0) {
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

/// The order to take a held ship off the slip while a more useful one waits
/// behind it. The yard serves its list in the order in which it was written.
fn jam<'a>(t: &Turn<'_, 'a>, m: &Investment, report: &Assessment) -> Option<&'a Value> {
    let lane: Vec<&Value> = list(t.w.view, "production")
        .iter()
        .filter(|q| {
            let s = t.book.get(text(q, "type"), text(q, "category"), 0, None);
            s.naval && !s.building
        })
        .collect();
    let (&head, behind) = lane.split_first()?;
    let weight =
        |q: &Value| focus::weight(t, m, report, text(q, "type"), text(q, "category"), false);
    let best = behind.iter().map(|q| weight(q)).max()?;
    if text(head, "state") != "paused"
        || !steps_aside(num(head, "progress").unwrap_or(100), weight(head), best)
    {
        return None;
    }
    t.w.offers
        .iter()
        .copied()
        .find(|x| x["kind"] == "cancel" && x["type"] == head["type"])
}

/// The same for the soldiers and the vehicles.
fn held_up<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    report: &Assessment,
    lane: &str,
) -> Option<&'a Value> {
    let line: Vec<&Value> = list(t.w.view, "production")
        .iter()
        .filter(|q| text(q, "category") == lane)
        .collect();
    let (&head, behind) = line.split_first()?;
    let weight = |q: &Value| focus::weight(t, m, report, text(q, "type"), lane, false);
    let best = behind.iter().map(|q| weight(q)).max()?;
    let done = num(head, "progress").unwrap_or(100);
    // From eighty percent on it is finished first.
    // Against a tank in the base nobody waits until the purse runs dry.
    let urgent = best > LIFELINE;
    if text(head, "state") != "paused" && !urgent || done >= focus::NEARLY || best <= weight(head) {
        return None;
    }
    t.w.offers
        .iter()
        .copied()
        .find(|x| x["kind"] == "cancel" && x["type"] == head["type"])
}

/// The order to give up a building that has got no money yet, while something
/// urgent has to go through the same lane.
fn idles<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    report: &Assessment,
    lane: &str,
) -> Option<&'a Value> {
    let head = list(t.w.view, "production")
        .iter()
        .find(|q| text(q, "category") == lane)?;
    if text(head, "state") != "paused" || num(head, "progress").unwrap_or(100) >= 10 {
        return None;
    }
    let code = text(head, "type");
    if lane != "building" || !industry::replaces(t, m, report, code) {
        outbid(t, m, report, code, lane)?;
    }
    t.w.offers
        .iter()
        .copied()
        .find(|x| x["kind"] == "cancel" && x["category"] == lane && x["type"] == code)
}

/// The urgent building that has to go through this lane before `code`.
fn outbid(
    t: &Turn,
    m: &Investment,
    report: &Assessment,
    code: &str,
    lane: &str,
) -> Option<&'static str> {
    // Without current neither of them works.
    if doctrine(t) != Doctrine::Standard
        || !t.policy.knobs.on("yard-order")
        || rush(t)
        || t.book.kind(code) == Kind::Power
    {
        return None;
    }
    let own = focus::weight(t, m, report, code, lane, false);
    let have = |kind| count_kind(t.w, t.book, kind) > 0;
    let next = wishes(report.fleet(t))
        .into_iter()
        .filter(|(_, c)| match *c {
            PILLBOX => lane == "defense" && have(Kind::Barracks),
            CONTROL => lane == "building" && have(Kind::Factory),
            _ => false,
        })
        .map(|(_, c)| (weight(t, m, report, c).unwrap_or(0), c))
        .max()?;
    (next.0 >= 9 && next.0 > own && next.1 != code).then_some(next.1)
}

/// Whether so many riflemen on the shore are more than robots can take. By the
/// square law a full group of fourteen beats sixteen of them and loses to
/// twenty. After a defeat a smaller crowd is enough to try something else.
fn swamps(crowd: usize, repelled: bool) -> bool {
    crowd
        >= if repelled {
            crate::airsea::landing::CROWD
        } else {
            TIDE
        }
}

/// Whether a held ship at this percentage makes room for a better one. Its
/// price comes back, so only the time is lost.
fn steps_aside(percent: i32, weight: i32, best: i32) -> bool {
    yields(percent) && best > weight
}

/// Whether a ship on the slip gives way. A nearly finished one is launched.
fn yields(percent: i32) -> bool {
    percent < 60
}

/// The naval mode knows neither jets nor superweapons.
fn wings(t: &Turn) -> bool {
    t.policy.mode != crate::options::MatchMode::NavalWar
}

fn fleet(t: &Turn, coast: Shore) -> Fleet {
    let n = |code: &str| t.w.count(&[code]);
    let robots = n(ROBOT);
    let controls = n(CONTROL);
    let landing_priority = landing_priority(t);
    let besieged = t.policy.knobs.on("siege-first")
        && t.intel.knowledge.contacts.iter().any(|c| {
            !c.fixed
                && t.w.frame.saturating_sub(c.seen) < 3600
                && crate::airsea::BESIEGERS.contains(&c.code.as_str())
        })
        || flak::sieges(t) > 0;
    // Robots shoot eight times at one rifleman. Four waves of eight were spent
    // on sixty of them while the first carrier waited at one percent.
    let tide = t.policy.knobs.on("crowd-decks") && swamps(t.intel.crowd, t.intel.repelled);
    let fort = fort(t) || tide;
    let horde = if engine::adaptive(t) {
        t.intel.knowledge.enemies.values().any(engine::flood)
            || t.policy.knobs.on("shore-prior")
                && likely_horde(t.w.faces_soviets(), engine::inspected(t).map(engine::light))
    } else {
        t.w.faces_soviets()
    };
    let mut f = Fleet {
        dolphins: n(DOLPHIN),
        destroyers: n(DESTROYER),
        carriers: if t.intel.becalmed {
            usize::MAX
        } else {
            n(CARRIER)
        },
        cruisers: n(CRUISER),
        robots,
        control: controls > 0,
        spare: t.policy.knobs.on("spare-control")
            && controls == 1
            && robots >= SQUAD
            && t.w.surplus.is_some_and(|spare| {
                spare.saturating_add(t.book.get(CONTROL, "building", 0, None).power) >= 0
            })
            // Losing control can strand the whole finishing party even
            // without a missile forecast. Do not evict another project for
            // an unavailable backup or divert the response to a landing.
            && (besieged
                || flak::foreseen(t)
                || landing_priority && sweeping(t) && !coast.landed
                    && t.w.offers.iter().any(|o| {
                        o["kind"] == "produce" && o["category"] == "building" && o["type"] == CONTROL
                    })),
        lab: count_kind(t.w, t.book, Kind::Lab) > 0,
        remnant: count_kind(t.w, t.book, Kind::Lab) == 0 && stranded(t),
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
        more: t.policy.knobs.on("rich-decks") && t.w.cash.is_some_and(|c| c >= 3500),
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
        first: false,
        idle: t.policy.knobs.on("idle-money") && t.w.cash.is_some_and(|c| c >= IDLE),
        yards: t.w.count(crate::knowledge::PORT_CODES),
        crowd: expected(
            t.intel.crowd,
            horde && t.policy.knobs.on("seal-wave") && t.policy.knobs.on("horde-escort"),
            controls > 0 && count_kind(t.w, t.book, Kind::Refinery) >= 2,
        ),
        tanya: t.w.count(&[TANYA]) > 0,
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
        fort,
        landing_priority,
        thrifty: t.policy.knobs.on("few-seals"),
        wakes: t.policy.knobs.on("wake-robots"),
        beaten: t.intel.repelled && t.policy.knobs.on("deck-first"),
        shells: fort && t.map.atlas.shells,
        sams: n(SAM),
        besieged,
        hulls: if t.policy.knobs.on("robot-guard") && t.policy.knobs.on("robot-tanks") {
            let c = t.intel.knowledge.contacts.iter();
            c.filter(|c| {
                !c.fixed
                    && t.w.frame.saturating_sub(c.seen) < 3600
                    && crate::airsea::HULLS.contains(&c.code.as_str())
            })
            .count()
        } else {
            0
        },
        storm: t.policy.knobs.on("sea-storm")
            && t.policy.superweapons
            && wings(t)
            && n(STORM) == 0
            && affords(
                t.w.count(crate::airsea::TRANSPORT) > 0,
                crate::airsea::outing::crew(t),
                t.w.cash.unwrap_or(0),
            ),
        blind: robots >= WAVE
            && t.w.frame > 15_000
            && !t.intel.knowledge.contacts.iter().any(|c| c.fixed),
        met: t
            .intel
            .knowledge
            .contacts
            .iter()
            .any(|c| c.fixed && c.cell.d(t.w.home) > 1600),
        boats: coast.landed
            || t.intel.knowledge.contacts.iter().any(|c| {
                crate::airsea::TRANSPORT.contains(&c.code.as_str())
                    && t.w.frame.saturating_sub(c.seen) < 3600
            }),
        horde,
        guarded: crate::airsea::outing::guarded(t).is_some(),
        thin: t.policy.knobs.on("sea-dock")
            && count_kind(t.w, t.book, Kind::Lab) > 0
            && count_kind(t.w, t.book, Kind::Refinery) > 0
            && t.w.count_codes(t.book.codes_of_role(Role::Miner)) < crew(stock(t)),
        raid: t.policy.knobs.on("small-raid")
            && !t.intel.repelled
            && robots < crate::airsea::landing::RAID,
        eye: !t.policy.knobs.on("sea-eye") || n(EYE) > 0,
        sky: t
            .intel
            .targets
            .iter()
            // The plane of a destroyer is the only thing that hits a dolphin.
            .any(|e| {
                e.enemy && e.stats.primary.base > 0 && flak::raider(&e.stats, flak::strict(t))
            })
            || besieged
            || t.policy.knobs.on("fort-siege")
                && wings(t)
                && (guardians(t)
                    || engine::adaptive(t)
                        && t.intel
                            .knowledge
                            .enemies
                            .values()
                            .any(|p| p.airfield || p.air > 0)),
    };
    f.first = t.policy.knobs.on("divers-first") && deep(f) > 0;
    f
}

/// The next step of the chain and the ships the purse should wait for.
pub(super) fn requests(t: &Turn, m: &Investment, report: &Assessment) -> Vec<(u8, String)> {
    if m.selling {
        return vec![];
    }
    let mut out: Vec<(u8, String)> = vec![];
    if (active(t) || t.policy.megawealth())
        && let Some((priority, code)) = report.shore(t).watch.and_then(shore::Watch::bid)
    {
        out.push((priority, code.to_owned()));
    }
    if !active(t) {
        return out;
    }
    if let Some(kind) = missing(t) {
        let codes = kind_codes(t.book, kind);
        let codes = codes
            .iter()
            .copied()
            .filter(|c| (kind == Kind::Dock) == crate::knowledge::PORT_CODES.contains(c));
        for code in codes {
            if let Some(plant) = grid::before(t, code) {
                out.push((246, plant.to_owned()));
                continue;
            }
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
    if t.policy.knobs.on("sea-miners")
        && !rush(t)
        && count_kind(t.w, t.book, Kind::Factory) > 0
        && m.active < hands(count_kind(t.w, t.book, Kind::Lab) > 0, stock(t))
    {
        let miners = t.book.codes_of_role(Role::Miner);
        out.extend(miners.iter().map(|c| (244, (*c).to_owned())));
    }
    let shore = report.shore(t);
    if shore.overrun {
        out.push((250, HUNTER.to_owned()));
    }
    let crew = fetches(t, report);
    if crew > 0 {
        let boats: Vec<Object> = (t.w.units.iter().copied())
            .filter(|u| crate::airsea::TRANSPORT.contains(&u.code))
            .collect();
        if boats.is_empty() {
            let codes = crate::airsea::TRANSPORT.iter();
            out.extend(codes.map(|c| (245, (*c).to_owned())));
        }
        let men = t.w.count_codes(t.book.codes_of_role(Role::Engineer));
        if men < crew && !boats.iter().any(|&b| t.w.loaded(b)) {
            let codes = t.book.codes_of_role(Role::Engineer).iter();
            out.extend(codes.map(|c| (245, (*c).to_owned())));
        }
    }
    if directs_fleet(t) {
        let f = report.fleet(t);
        if rush(t) {
            if recruits(t, f.commandos) {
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
        if f.storm && t.w.surplus.is_some_and(|s| s < 200) && f.dolphins >= need(f) {
            out.extend(
                kind_codes(t.book, Kind::Power)
                    .iter()
                    .map(|c| (243, (*c).to_owned())),
            );
        }
        out.extend(
            wishes(f)
                .into_iter()
                .filter(|(_, c)| ![ROBOT, CONTROL].contains(c) || leads_robots(t))
                .filter(|(_, c)| ![CARRIER, EYE].contains(c) || t.policy.knobs.on("sea-decks"))
                .map(|(p, c)| (p, c.to_owned())),
        );
    }
    out
}

/// Credits that lie on the home island. Nothing grows back fast enough, so
/// this is what the whole game is paid with.
pub(crate) fn stock(t: &Turn) -> i64 {
    let near = |p: Cell| p.d(t.w.home) <= FIELD * FIELD;
    let seen = if t.policy.knobs.on("ore-memory") {
        // The richest field of one map was taken for a third of its worth, and
        // two workers had to pay for the whole game.
        let known = t.map.ore.iter().filter(|x| near(*x.0)).map(|x| x.1);
        let listed = t.map.atlas.lodes.iter().filter(|x| near(x.0));
        known.sum::<i64>() + listed.map(|x| t.map.hidden_ore(x.0, x.1)).sum::<i64>()
    } else {
        t.w.samples()
            .filter(|(p, c)| c.kind == Some(5) && near(*p))
            .filter_map(|(_, c)| c.ore)
            .sum()
    };
    if t.policy.knobs.on("ore-prior") {
        prospect(seen, t.w.frame)
    } else {
        seen
    }
}

/// Ore that is to be expected. The first workers uncover the field cell by
/// cell, and what lies in the dark counts as well: no island among the known
/// sea maps holds less than this.
fn prospect(seen: i64, now: u32) -> i64 {
    if now < CHARTED {
        seen.max(24_000)
    } else {
        seen
    }
}

/// Workers that the field feeds until they have earned their price twice.
fn crew(stock: i64) -> usize {
    (stock / 6_000).clamp(2, 6) as usize
}

/// Engineers for a trip to the islets. It would pay from the first minute on,
/// but rivals bring destroyers at five thousand frames. A boat without a pack
/// is lost, and the lab comes two minutes later.
fn fetches(t: &Turn, report: &Assessment) -> usize {
    if report.shore(t).overrun {
        return 0;
    }
    if t.policy.knobs.on("first-ferry")
        && !rush(t)
        && t.w.count(crate::knowledge::PORT_CODES) > 0
        && dawn(t.w.frame, last_ship(t), DAWN.0)
    {
        return crate::airsea::outing::crew(t);
    }
    // A boat that is there already costs nothing. Its men return twice their
    // price at once, and the derrick opens the ore of its island.
    let boat = t.policy.knobs.on("boat-rounds") && t.w.count(crate::airsea::TRANSPORT) > 0;
    if rush(t)
        || !goes(t.w.frame, boat, !t.map.atlas.wells.is_empty())
            && !crate::colony::calls(t, stock(t))
        || t.w.count(crate::knowledge::PORT_CODES) == 0
    {
        return 0;
    }
    let f = report.fleet(t);
    let dry = boat || t.policy.knobs.on("late-trip") && t.w.frame >= SPENT;
    if (!f.lab || !escorted(f, dry)) && !broke(t) || !calm(t) {
        return 0;
    }
    crate::airsea::outing::crew(t)
}

/// Whether the fleet can spare a boat. Once the ore at home is gone, nothing
/// but such a trip pays for the ships that are still missing.
fn escorted(f: Fleet, dry: bool) -> bool {
    let (dolphins, robots) = (need(f), guard(f.hulls));
    if dry {
        f.dolphins >= dolphins.min(4)
    } else {
        f.dolphins >= dolphins && f.robots >= robots
    }
}

/// Whether a boat gets across alone. Nobody has seen an enemy ship for a while,
/// and the time of the first submarines is over.
pub(crate) fn calm(t: &Turn) -> bool {
    let last = last_ship(t);
    quiet(t.w.frame, last) || early(t) || broke(t) && passage(t)
}

/// Whether the ore at home is gone. In one match four derricks were in reach for
/// thirty-five thousand frames, and the last coins went into single robots
/// because two destroyers were in sight somewhere.
fn broke(t: &Turn) -> bool {
    t.policy.knobs.on("poor-trip")
        && !t.map.atlas.islets.is_empty()
        && spent(t.w.frame, stock(t), FETCH)
}

/// The same with a purse that does not even cover a full boat.
pub(crate) fn poor(t: &Turn) -> bool {
    broke(t) && t.w.cash.is_some_and(|c| c < 2_000)
}

fn spent(now: u32, ore: i64, end: u32) -> bool {
    (POOR.0..=end).contains(&now) && ore < POOR.1
}

/// Whether no fighting ship has lately been near the beach or the next derrick.
fn passage(t: &Turn) -> bool {
    let Some(goal) = crate::airsea::outing::target(t) else {
        return false;
    };
    !ships(t).any(|c| {
        t.w.frame.saturating_sub(c.seen) < LULL.1
            && [t.w.home, goal]
                .iter()
                .any(|p| p.d(c.cell) <= CLEAR * CLEAR)
    })
}

/// Whether the first boat of all may still leave.
pub(crate) fn early(t: &Turn) -> bool {
    t.policy.knobs.on("first-ferry") && dawn(t.w.frame, last_ship(t), DAWN.1)
}

/// When a fighting ship of the enemy was last seen.
fn last_ship(t: &Turn) -> Option<u32> {
    ships(t).map(|c| c.seen).max()
}

/// Fighting ships of the enemy, as last seen.
fn ships<'t>(t: &'t Turn) -> impl Iterator<Item = &'t crate::memory::Contact> {
    (t.intel.knowledge.contacts.iter())
        .filter(|c| !c.fixed && !crate::airsea::TRANSPORT.contains(&c.code.as_str()))
        .filter(|c| t.book.get(&c.code, &c.category, 0, None).naval)
}

/// Whether the sea is still empty. The slip lies idle for three thousand frames
/// before the lab stands, and three derricks pay for the boat and its men on
/// the spot. One rival held all six of them before our first boat was ready.
fn dawn(now: u32, last: Option<u32>, end: u32) -> bool {
    now <= end && last.is_none()
}

/// Whether the storm may take all the income of ten thousand frames. As long as
/// derricks wait for a boat, the boat comes first.
fn affords(boat: bool, derricks: usize, cash: i32) -> bool {
    boat || derricks == 0 || cash >= 4_000
}

/// Whether a boat load of conscripts has to be expected. Nobody can look at
/// the other island before the first boat lands, so the country, which the
/// list of players shows, stands in for a sighting until there is one.
fn likely_horde(drills: bool, light: Option<bool>) -> bool {
    drills && light != Some(true)
}

/// Whether a trip pays at this time. Where two derricks stand behind the base
/// the first dolphins are worth more, until the ore at home runs out.
fn pays(now: u32, wells: bool) -> bool {
    now <= FETCH && (!wells || now >= SPENT)
}

/// The same with a boat that may be there already.
fn goes(now: u32, boat: bool, wells: bool) -> bool {
    boat && now <= FETCH || pays(now, wells)
}

fn quiet(now: u32, last: Option<u32>) -> bool {
    now >= LULL.0 && last.is_none_or(|at| now.saturating_sub(at) >= LULL.1)
}

/// Workers that go before the ships. The first dolphins of a rival arrive at
/// ten thousand frames, and until then nothing earns more than a third worker.
fn hands(lab: bool, stock: i64) -> usize {
    if lab { crew(stock) } else { crew(stock).min(3) }
}

fn docks(stock: i64) -> usize {
    match stock {
        ..=9_999 => 1,
        10_000..=39_999 => 2,
        _ => 3,
    }
}

/// Missile men that are still missing against so many tanks. One damaged tank
/// once burned down a whole base in seven thousand frames, while the money went
/// into dolphins, a commando and engineers for the next trip.
fn hunters(tanks: usize, have: usize) -> usize {
    if tanks == 0 {
        return 0;
    }
    (tanks * 2 + 1).min(6).saturating_sub(have)
}

fn offered(t: &Turn, code: &str) -> bool {
    let mut lists =
        t.w.offers
            .iter()
            .copied()
            .chain(list(t.w.view, "production"));
    lists.any(|x| text(x, "type") == code)
}

/// How urgent a credit of this item is while the purse covers only a part.
pub(super) fn weight(t: &Turn, m: &Investment, report: &Assessment, code: &str) -> Option<i32> {
    if code == HUNTER && report.shore(t).overrun {
        return Some(LIFELINE + 1);
    }
    if rush(t) && [ROBOT, CONTROL].contains(&code) {
        return Some(9);
    }
    if active(t) && flak::urgent(t, code) {
        return Some(ROOF);
    }
    if (active(t) || t.policy.megawealth())
        && let Some(rank) = report.shore(t).watch.and_then(|w| w.rank(code))
    {
        return Some(rank);
    }
    if (crate::airsea::TRANSPORT.contains(&code) || t.book.has_role(code, Role::Engineer))
        && active(t)
        && fetches(t, report) > 0
    {
        return Some(if broke(t) { RESCUE } else { 9 });
    }
    if lifeline::cut(t) && t.book.kind(code) == Kind::Refinery {
        return Some(LIFELINE);
    }
    active(t).then(|| {
        rank(
            code,
            t.book.kind(code),
            t.book.has_role(code, Role::Miner),
            m.active,
            t.policy.knobs.on("sea-miners"),
            report.fleet(t),
        )
    })?
}

fn rank(
    code: &str,
    kind: Kind,
    miner: bool,
    workers: usize,
    greedy: bool,
    f: Fleet,
) -> Option<i32> {
    let held = f.dolphins >= need(f);
    Some(match code {
        CONTROL if asleep(f) => LIFELINE,
        CONTROL if f.spare => 9,
        ROBOT | CONTROL if f.landing_priority || f.robots < guard(f.hulls) => 9,
        DOLPHIN if deep(f) > 0 && !held || f.dolphins < 2 => 9,
        DOLPHIN if !held => 5,
        CRUISER => 7,
        PILLBOX if f.boxes < boxes(f) => 9,
        COMMANDO if (f.horde || f.boats) && f.commandos == 0 => 9,
        // They clear the way for the robots, so they come first.
        COMMANDO | TANYA
            if f.crowd >= crate::airsea::landing::CROWD && (raids(f) || f.commandos < GUARDS) =>
        {
            9
        }
        COMMANDO => 5,
        ROBOT if f.raid && f.dolphins >= 2 => 8,
        EYE if f.blind => 9,
        JET if f.siege > 0 => 9,
        CANNON => 8,
        EYE | STORM => 6,
        DESTROYER if f.foes > 0 && !f.lab => 7,
        CONTROL => 6,
        SAM if f.sky && f.fort && f.sams < 1 => 9,
        CARRIER if saves(f) => 7,
        CARRIER => 5,
        ROBOT => 4,
        // One worker brings a thousand credits in 2,500 frames. In a lost match
        // the second refinery stood paused for 25,000 frames behind an endless
        // line of robots, and four workers paid for the war against seven.
        _ if f.thin && kind == Kind::Refinery => DOCK,
        _ if f.thin && miner && workers >= 3 => 10,
        _ if miner => match workers {
            0..=2 if greedy => 9,
            0..=2 => 8,
            3 if greedy && f.lab => 8,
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
    active(t) && !liquidate::clearing(t) && matches!(kind, Kind::Radar | Kind::Lab | Kind::Dock)
}

fn crossing_available(t: &Turn) -> bool {
    let crossing = |code: &str| {
        crate::knowledge::PORT_CODES.contains(&code)
            || crate::airsea::TRANSPORT.contains(&code)
            || code == "SHAD"
    };
    let naval = |q: &serde_json::Value| q["category"] == "naval" || crossing(text(q, "type"));
    t.w.bases.iter().chain(&t.w.units).any(|u| crossing(u.code))
        || list(t.w.view, "production").iter().any(naval)
        || t.w
            .offers
            .iter()
            .any(|a| matches!(text(a, "kind"), "produce" | "place") && naval(a))
}

/// Whether the island can afford this now. An enemy ashore lifts the rule.
pub(super) fn keeps(t: &Turn, m: &Investment, report: &Assessment, code: &str) -> bool {
    if !active(t) {
        return true;
    }
    // Landlocked Yard. A water barrier alone does not grant a naval build
    // chain. Do not veto legal armor for a dock that cannot be ordered.
    if t.policy.mode == crate::options::MatchMode::Standard
        && t.policy.sealed
        && TANK.contains(&code)
        && t.w.cash.is_some_and(|c| c >= 4500)
        && count_kind(t.w, t.book, Kind::Factory) > 0
        && !crossing_available(t)
    {
        return true;
    }
    if lifeline::cut(t) {
        return lifeline::keeps(t, code)
            || m.imminent && report.shore(t).landed
            || code == HUNTER && report.shore(t).overrun;
    }
    // A home defence bid can come from outside the fleet list. Leave
    // its choice and quantity to the common planner, including on islands.
    if report.pickets(t).urgent(t, code) {
        return true;
    }
    if let Some(bids) = report.bids(t, m) {
        return bids.keeps(code);
    }
    if flak::urgent(t, code) {
        return true;
    }
    // They cannot cross, and three are enough against planes.
    if crate::airsea::FERRY_SUPPORT.contains(&code) {
        let f = report.fleet(t);
        let most = if f.first && f.dolphins < need(f) {
            1
        } else {
            3
        };
        if t.w.count(crate::airsea::FERRY_SUPPORT) >= most {
            return false;
        }
    }
    let shore = report.shore(t);
    if m.imminent && shore.landed
        || code == HUNTER && shore.overrun
        || shore.watch.is_some_and(|w| w.code == code)
    {
        return true;
    }
    let kind = t.book.kind(code);
    if t.book.facts(code).is_building {
        if grid::before(t, code).is_some() {
            return false;
        }
        let lane = if kind == Kind::Defense || code == STORM {
            "defense"
        } else {
            "building"
        };
        if outbid(t, m, report, code, lane).is_some() {
            return false;
        }
    }
    if rush(t) {
        let have = |k| count_kind(t.w, t.book, k);
        return code == ROBOT
            || code == CONTROL
            || kind == Kind::Power
            || code == COMMANDO && recruits(t, report.fleet(t).commandos)
            || (CHAIN[..4].contains(&kind) || raid(t) && RAID.contains(&kind)) && have(kind) == 0
            || t.book.has_role(code, Role::Miner) && m.active < 2
            || surplus(t) && missing(t) == Some(kind)
            // A derrick returns twice the price of the man at once.
            || t.book.has_role(code, Role::Engineer)
                && bold(t)
                && t.policy.knobs.on("rush-wells")
            || SCOUT.contains(&code) && t.w.count(SCOUT) == 0
            || t.book.role(code) == Role::Mcv;
    }
    let early = missing(t).is_some();
    let n = |codes: &[&str]| t.w.count(codes);
    let facts = t.book.facts(code);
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
            Kind::Dock => !hold_dock(t),
            Kind::Refinery => {
                let have = count_kind(t.w, t.book, kind);
                have == 0 || !early && have < docks(stock(t))
            }
            // Four of them stood on an island whose two workers could not feed one.
            Kind::Factory => match count_kind(t.w, t.book, kind) {
                0 => true,
                n if t.policy.knobs.on("one-works") => {
                    !early && n < 2 && t.w.cash.is_some_and(|c| c >= WORKS)
                }
                _ => !early,
            },
            Kind::Barracks | Kind::Radar | Kind::Lab => count_kind(t.w, t.book, kind) == 0,
            // Nobody walks up to a bunker here. Idle money may still build one.
            Kind::Defense if code == PILLBOX => {
                let f = report.fleet(t);
                !early && (f.boats || f.horde) || t.w.cash.is_some_and(|c| c > 3000)
            }
            Kind::Defense if code == CANNON => {
                let f = report.fleet(t);
                !early && f.cannons == 0 && (f.foes > 0 || f.boats)
            }
            Kind::Defense => !early && (report.fleet(t).sky || t.w.cash.is_some_and(|c| c > 3000)),
            _ if code == CONTROL && (report.fleet(t).hulls > 0 || report.fleet(t).spare) => true,
            _ if code == CONTROL
                && (report.fleet(t).landing_priority || asleep(report.fleet(t))) =>
            {
                true
            }
            _ if code == CONTROL && saves(report.fleet(t)) => report.fleet(t).idle,
            _ => !early,
        };
    }
    if SCOUT.contains(&code) {
        return n(SCOUT) == 0;
    }
    let s = t.book.get(code, "", 0, None);
    if s.naval {
        return !crate::airsea::TRANSPORT.contains(&code)
            || fetches(t, report) > 0 && n(crate::airsea::TRANSPORT) == 0
            || !early && n(&[ROBOT]) == 0;
    }
    if code == ROBOT && n(&[ROBOT]) < guard(report.fleet(t).hulls) {
        return true;
    }
    // The last houses fall to robots, with or without a radar.
    if code == ROBOT && report.fleet(t).landing_priority {
        return true;
    }
    if code == ROBOT && saves(report.fleet(t)) && !report.fleet(t).idle {
        return false;
    }
    if code == ROBOT || s.air || s.aircraft {
        return !early || code == JET && report.fleet(t).siege > 0;
    }
    if crate::airsea::landing::COMMANDOS.contains(&code) {
        let f = report.fleet(t);
        return f.commandos
            < if early {
                usize::from(f.horde || f.boats)
            } else {
                squad(f.crowd)
            };
    }
    // Soldiers and cars that cannot cross only watch the shore.
    if facts.lane == crate::rules::Lane::Infantry {
        return n(crate::knowledge::BASIC_INFANTRY_CODES) < if early { 2 } else { 6 };
    }
    !early
        && report.fleet(t).sky
        && n(crate::airsea::FERRY_SUPPORT) < 2
        && crate::airsea::FERRY_SUPPORT.contains(&code)
}

#[cfg(test)]
mod opening_tests;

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
    fn a_full_purse_buys_carriers_behind_a_screen() {
        let f = Fleet {
            lab: true,
            control: true,
            dolphins: SCREEN,
            carriers: 4,
            robots: WAVE,
            more: true,
            ..Default::default()
        };
        assert!(picks(f).contains(&CARRIER));
        assert!(!picks(Fleet { more: false, ..f }).contains(&CARRIER));
        assert!(
            !picks(Fleet {
                carriers: FLOTILLA,
                ..f
            })
            .contains(&CARRIER)
        );
        let bare = Fleet {
            dolphins: SCREEN - 1,
            ..f
        };
        assert!(!picks(bare).contains(&CARRIER), "nobody screens them");
        // A closed strait stops them all.
        let shut = Fleet {
            carriers: usize::MAX,
            ..f
        };
        assert!(!picks(shut).contains(&CARRIER));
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
        let r =
            |code, miner, workers, f| rank(code, Kind::Other, miner, workers, false, f).unwrap();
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
        assert_eq!(rank("E1", Kind::Other, false, 3, false, calm), None);
    }

    #[test]
    fn the_next_refinery_does_not_wait_behind_an_endless_line_of_robots() {
        // How soon an item gets its money, as the purse sorts them.
        let turn = |code, kind, miner, workers, price: i32, f| {
            price / rank(code, kind, miner, workers, true, f).unwrap()
        };
        let few = Fleet {
            lab: true,
            dolphins: 8,
            thin: true,
            ..Default::default()
        };
        let dock = |f| turn("GAREFN", Kind::Refinery, false, 4, 2_000, f);
        let robot = |f| turn(ROBOT, Kind::Other, false, 4, 600, f);
        let worker = |n, f| turn("CMIN", Kind::Other, true, n, 1_400, f);
        assert!(dock(few) < robot(few) && worker(4, few) < robot(few));
        assert!(dock(few) < worker(4, few), "it brings a worker along");
        // The guns and the pack that are missing still come first.
        let boxes = Fleet { boats: true, ..few };
        assert!(turn(PILLBOX, Kind::Defense, false, 4, 500, boxes) < dock(boxes));
        let bare = Fleet { dolphins: 1, ..few };
        assert!(turn(DOLPHIN, Kind::Other, false, 4, 500, bare) < dock(bare));
        // With enough workers it is a building like any other.
        let full = Fleet { thin: false, ..few };
        assert!(dock(full) > robot(full) && worker(4, full) > robot(full));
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
    fn a_new_yard_keeps_away_from_the_ship_that_sank_the_old_one() {
        let far = 30 * 30;
        // Thirty cells more from home are worth it, a detour of fifty is not.
        assert!(ambush(5 * 5) > far + ambush(far));
        assert!(ambush(5 * 5) < 50 * 50);
        assert_eq!(ambush(LURK * LURK), 0);
        assert!(ambush(0) > ambush(100));
    }

    #[test]
    fn a_dry_island_sends_its_boat_with_a_smaller_escort() {
        let f = Fleet {
            lab: true,
            foes: 5,
            hulls: 2,
            dolphins: 7,
            ..Default::default()
        };
        assert!(need(f) > 7 && guard(f.hulls) > f.robots);
        assert!(!escorted(f, false), "the fleet comes first");
        assert!(escorted(f, true), "there is no money for a fleet");
        assert!(!escorted(Fleet { dolphins: 3, ..f }, true));
        assert!(escorted(
            Fleet {
                foes: 0,
                hulls: 0,
                ..f
            },
            false
        ));
    }

    #[test]
    fn a_base_without_yard_and_lab_spends_what_is_left() {
        let f = Fleet {
            control: true,
            fort: true,
            foes: 1,
            hulls: 1,
            robots: 2,
            destroyers: 2,
            commandos: SWIMMERS,
            ..Default::default()
        };
        assert!(picks(f).is_empty(), "the lab will be built again");
        let last = Fleet { remnant: true, ..f };
        assert_eq!(picks(last), [ROBOT, DESTROYER]);
        assert!(saves(f) && !saves(last), "no deck can come any more");
        let crowd = Fleet { crowd: 30, ..last };
        assert_eq!(picks(crowd)[0], COMMANDO);
        let full = Fleet {
            robots: HOST,
            destroyers: 4,
            ..last
        };
        assert!(picks(full).is_empty());
        let dark = Fleet {
            control: false,
            foes: 0,
            hulls: 0,
            ..last
        };
        assert!(picks(dark).is_empty(), "robots stand still without control");
    }

    #[test]
    fn riflemen_over_there_call_for_commandos() {
        let f = Fleet {
            lab: true,
            control: true,
            dolphins: 6,
            commandos: SWIMMERS,
            ..Default::default()
        };
        assert!(!picks(f).contains(&COMMANDO) && !picks(f).contains(&TANYA));
        let crowd = Fleet { crowd: 24, ..f };
        assert!(picks(crowd).contains(&COMMANDO) && picks(crowd).contains(&TANYA));
        assert_eq!((squad(0), squad(8), squad(24), squad(90)), (3, 4, 7, 7));
        assert_eq!(squad(expected(0, true, true)), 5, "before the first look");
        assert_eq!(expected(0, false, true), 0);
        assert_eq!(expected(30, true, true), 30);
        assert_eq!(expected(0, true, false), 0, "the economy comes first");
        assert_eq!(expected(30, false, false), 30, "they are here");
        let full = Fleet {
            commandos: 7,
            tanya: true,
            ..crowd
        };
        assert!(!picks(full).contains(&COMMANDO) && !picks(full).contains(&TANYA));
    }

    #[test]
    fn pillboxes_alone_are_no_fortress() {
        const BODY: i32 = 180;
        let (pillbox, coil) = (bite(12, 26, BODY), bite(200, 80, BODY));
        assert!(coil >= COIL && pillbox * 4 < coil);
        assert!(12 * pillbox + coil < FORT as i32 * COIL);
        assert!(5 * coil >= FORT as i32 * COIL);
        assert_eq!((bite(-5, 26, BODY), bite(12, 0, BODY)), (0, 1_200));
    }

    #[test]
    fn idle_money_buys_robots_beside_the_carriers() {
        let f = Fleet {
            lab: true,
            control: true,
            fort: true,
            dolphins: 12,
            carriers: 1,
            yards: 1,
            ..Default::default()
        };
        assert!(saves(f) && !picks(f).contains(&ROBOT));
        let idle = Fleet { idle: true, ..f };
        assert!(picks(idle).contains(&ROBOT) && picks(idle).contains(&YARD));
        let place = |c| picks(idle).iter().position(|x| *x == c);
        assert!(place(CARRIER) < place(ROBOT), "the decks still go first");
        let full = Fleet {
            robots: HOST,
            yards: 2,
            ..idle
        };
        assert!(!picks(full).contains(&ROBOT) && !picks(full).contains(&YARD));
        let blind = Fleet {
            control: false,
            ..idle
        };
        assert!(picks(blind).contains(&CONTROL));
    }

    #[test]
    fn dark_ground_counts_as_a_common_field_at_first() {
        assert_eq!(hands(false, prospect(11_525, 4_600)), 3);
        assert_eq!(prospect(39_000, 4_600), 39_000, "a rich one");
        assert_eq!(prospect(5_000, CHARTED), 5_000, "now it is known");
    }

    #[test]
    fn a_small_field_feeds_a_small_crew() {
        assert_eq!((crew(0), docks(0)), (2, 1));
        assert_eq!((crew(24_000), docks(24_000)), (4, 2));
        assert_eq!((crew(39_000), docks(39_000)), (6, 2));
        assert_eq!((crew(900_000), docks(900_000)), (6, 3));
    }

    #[test]
    fn workers_go_before_the_ships_as_far_as_the_field_feeds_them() {
        assert_eq!(hands(false, 24_000), 3);
        assert_eq!(hands(true, 24_000), 4);
        // A bare island feeds two.
        assert_eq!(hands(false, 3_000), 2);
        let fight = Fleet {
            lab: true,
            foes: 3,
            dolphins: 1,
            ..Default::default()
        };
        let miner = |n, greedy| rank("CMIN", Kind::Other, true, n, greedy, fight).unwrap();
        let ship = rank(DOLPHIN, Kind::Other, false, 2, true, fight).unwrap();
        assert!(miner(2, true) >= ship);
        assert!(miner(2, false) < ship && miner(3, true) < ship);
    }

    /// Whether missile men are ordered before everything else while this enemy
    /// stands at `at`, with so many of them already in the base.
    fn summons(foe: &str, at: i32, have: usize, switches: &[&str]) -> bool {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=GGI\n2=E2\n[VehicleTypes]\n1=TTNK\n[BuildingTypes]\n1=GACNST\n\
             2=GAPILE\n[GGI]\nStrength=100\nCost=400\n[E2]\nStrength=125\nCost=100\nPrimary=Gun\n\
             [TTNK]\nStrength=300\nCost=1200\nSpeed=6\nPrimary=Gun\n\
             [Gun]\nDamage=100\nROF=60\nRange=4\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,\
             100%,100%,100%,100%,100%,100%,100%\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
             [GAPILE]\nStrength=500\nFactory=InfantryType\n",
        );
        let class = if foe == "TTNK" { "vehicle" } else { "infantry" };
        let men: Vec<_> = (0..have)
            .map(|i| {
                serde_json::json!({"id":format!("g{i}"),"type":"GGI","category":"infantry",
                    "x":7,"y":5,"health":100})
            })
            .collect();
        let v = serde_json::json!({"tick":600,"frame":9_600,"rally":[5,5],"units":men,
            "actions":[{"id":"p","kind":"produce","category":"infantry","type":"GGI"}],
            "neutralBuildings":[],"production":[],"terrain":[],
            "enemies":[{"id":"e","type":foe,"category":class,"x":at,"y":5,"health":50}],
            "buildings":[{"id":"h","type":"GACNST","category":"building","x":5,"y":5,"health":100},
                {"id":"b","type":"GAPILE","category":"building","x":9,"y":9,"health":100}]});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = Opening::Island;
        let mut policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        policy.sealed = true;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let m = Investment::default();
        let first = weight(&t, &m, &Assessment::default(), HUNTER).is_some_and(|x| x > LIFELINE);
        let asked = requests(&t, &m, &Assessment::default())
            .iter()
            .any(|r| r.1 == HUNTER);
        assert_eq!(first, asked);
        first
    }

    #[test]
    fn a_tank_on_our_ground_calls_for_missile_men() {
        assert!(summons("TTNK", 12, 0, &[]));
        assert!(summons("TTNK", 12, 2, &[]));
        assert!(!summons("TTNK", 12, 3, &[]), "three stop one tank");
        assert!(!summons("TTNK", 40, 0, &[]), "it is far away");
        assert!(!summons("E2", 12, 0, &[]), "a pillbox stops conscripts");
        assert!(!summons("TTNK", 12, 0, &["--ablate", "tank-ashore"]));
        assert_eq!([hunters(0, 0), hunters(1, 1), hunters(9, 0)], [0, 2, 6]);
    }

    /// Whether this item is taken out of its lane at `done` percent while an
    /// enemy is ashore or not, and whether it may be ordered again.
    fn gives_way(code: &str, done: i32, foe: bool, switches: &[&str]) -> (bool, bool) {
        let book = crate::rules::tests::compile(
            "[General]\nPrerequisiteTech=GATECH\n[InfantryTypes]\n1=E2\n[VehicleTypes]\n1=DLPH\n[BuildingTypes]\n1=GACNST\n2=GAPILE\n3=GAPOWR\n\
             4=GAREFN\n5=GAWEAP\n6=GAYARD\n7=GAAIRC\n8=GATECH\n9=GAPILL\n10=ATESLA\n\
             [DLPH]\nStrength=200\nCost=500\nNaval=yes\nOrganic=yes\n\
             [E2]\nStrength=125\nCost=100\nPrimary=Gun\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
             [GAPILE]\nStrength=500\nCost=500\nFactory=InfantryType\n\
             [GAPOWR]\nStrength=750\nCost=800\nPower=200\n\
             [GAREFN]\nStrength=1000\nCost=2000\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\n\
             [GAWEAP]\nStrength=1000\nCost=2000\nFactory=UnitType\n\
             [GAYARD]\nStrength=1000\nCost=1000\nNaval=yes\nFactory=UnitType\n\
             [GAAIRC]\nStrength=600\nCost=1000\nRadar=yes\n\
             [GATECH]\nStrength=500\nCost=2000\n\
             [GAPILL]\nStrength=400\nCost=500\nIsBaseDefense=yes\nPrimary=Gun\n\
             [ATESLA]\nStrength=600\nCost=1500\nIsBaseDefense=yes\nPrimary=Gun\n\
             [Gun]\nDamage=50\nROF=26\nRange=5\nWarhead=AP\n[AP]\nVerses=100%,100%,100%,100%,\
             100%,100%,100%,100%,100%,100%,100%\n",
        );
        let lane = if book.kind(code) == Kind::Defense {
            "defense"
        } else {
            "building"
        };
        let houses: Vec<_> = [
            "GACNST", "GAPILE", "GAPOWR", "GAREFN", "GAWEAP", "GAYARD", "GAAIRC", "GATECH",
        ]
        .iter()
        .enumerate()
        .map(|(i, c)| {
            serde_json::json!({"id":format!("h{i}"),"type":c,"category":"building",
                    "x":5 + 5 * i,"y":5,"health":100})
        })
        .collect();
        let ships: Vec<_> = (0..4)
            .map(|i| {
                serde_json::json!({"id":format!("d{i}"),"type":"DLPH","category":"vehicle",
                    "x":20 + i,"y":15,"health":100})
            })
            .collect();
        let foes: Vec<_> = (0..i32::from(foe))
            .map(|_| {
                serde_json::json!({"id":"e","type":"E2","category":"infantry","x":12,"y":12,
                    "health":100})
            })
            .collect();
        let v = serde_json::json!({"tick":600,"frame":9_600,"rally":[5,5],"units":ships,
            "economy":{"credits":600,"powerOutput":600,"powerDrain":100},
            "actions":[{"id":"c","kind":"cancel","category":lane,"type":code}],
            "neutralBuildings":[],"terrain":[],"enemies":foes,"buildings":houses,
            "production":[{"category":lane,"type":code,"state":"paused","progress":done}]});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = Opening::Island;
        let mut policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        policy.sealed = true;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let m = Investment::default();
        (
            idles(&t, &m, &Assessment::default(), lane).is_some(),
            outbid(&t, &m, &Assessment::default(), code, lane).is_none(),
        )
    }

    #[test]
    fn an_unpaid_tower_makes_room_for_the_pillbox() {
        assert_eq!(gives_way("ATESLA", 0, true, &[]), (true, false));
        assert!(!gives_way("ATESLA", 40, true, &[]).0, "it was paid for");
        assert_eq!(
            gives_way("ATESLA", 0, false, &[]),
            (false, true),
            "no hurry"
        );
        assert_eq!(gives_way("GAPILL", 0, true, &[]), (false, true));
        assert_eq!(
            gives_way("GAREFN", 0, true, &[]),
            (false, true),
            "other lane"
        );
        assert_eq!(gives_way("GAPOWR", 0, true, &[]), (false, true));
        let off = ["--ablate", "yard-order"];
        assert_eq!(gives_way("ATESLA", 0, true, &off), (false, true));
    }

    /// What is cancelled while this list stands at the barracks: code, state and
    /// percentage of each item.
    fn cancelled(lane: &[(&str, &str, i32)], switches: &[&str]) -> Option<String> {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=GGI\n2=GHOST\n3=TANY\n[BuildingTypes]\n1=GACNST\n\
             [GGI]\nStrength=100\nCost=400\n[GHOST]\nStrength=125\nCost=1000\n\
             [TANY]\nStrength=125\nCost=1500\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n",
        );
        let list: Vec<_> = lane
            .iter()
            .map(|(code, state, done)| {
                serde_json::json!({"category":"infantry","type":code,"state":state,
                    "progress":done})
            })
            .collect();
        let cancels: Vec<_> = lane
            .iter()
            .enumerate()
            .map(|(i, (code, ..))| {
                serde_json::json!({"id":format!("no-{i}"),"kind":"cancel",
                    "category":"infantry","type":code})
            })
            .collect();
        let v = serde_json::json!({"tick":2500,"frame":40_000,"rally":[5,5],"units":[],
            "actions":cancels,"neutralBuildings":[],"production":list,"enemies":[],
            "terrain":[],"buildings":[{"id":"h","type":"GACNST","category":"building",
                "x":5,"y":5,"health":100}]});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = Opening::Island;
        let mut policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        policy.sealed = true;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let mut out = vec![];
        let m = Investment::default();
        release(&t, &m, &mut Activity::default(), &mut out);
        out.first().map(|(_, o)| match o {
            Offered(x) => text(x, "type").to_owned(),
            _ => "?".to_owned(),
        })
    }

    #[test]
    fn a_held_soldier_does_not_block_the_barracks() {
        let held = [("GGI", "paused", 10), ("GHOST", "queued", 0)];
        assert_eq!(cancelled(&held, &[]).as_deref(), Some("GGI"));
        assert_eq!(cancelled(&held, &["--ablate", "lane-order"]), None);
        let busy = [("GGI", "building", 10), ("GHOST", "queued", 0)];
        assert_eq!(cancelled(&busy, &[]), None, "it is on its way");
        let ready = [("GGI", "paused", 80), ("GHOST", "queued", 0)];
        assert_eq!(cancelled(&ready, &[]), None, "almost there");
        let equal = [("GHOST", "paused", 10), ("GHOST", "queued", 0)];
        assert_eq!(cancelled(&equal, &[]), None, "nothing better waits");
        assert_eq!(cancelled(&held[..1], &[]), None, "nobody waits");
        assert_eq!(cancelled(&[], &[]), None);
    }

    #[test]
    fn the_first_boat_leaves_before_the_first_submarine() {
        assert!(dawn(4_400, None, DAWN.0) && dawn(8_500, None, DAWN.1));
        assert!(!dawn(7_001, None, DAWN.0), "too late to pay before the lab");
        assert!(!dawn(4_400, Some(4_000), DAWN.0), "somebody is out there");
        assert!(!quiet(8_500, None), "the old rule waits for them");
        assert!(!dawn(12_000, None, DAWN.1) && quiet(12_000, None));
    }

    #[test]
    fn a_derrick_comes_first_once_the_ore_is_gone() {
        assert!(spent(24_000, 900, FETCH) && spent(POOR.0, 0, FETCH));
        assert!(
            spent(18_000, 6_000, FETCH),
            "while there is money for a boat"
        );
        assert!(!spent(24_000, POOR.1, FETCH), "the miners still work");
        assert!(
            !spent(9_000, 0, FETCH),
            "nobody has looked at the field yet"
        );
        assert!(!spent(FETCH + 1, 0, FETCH), "too late to pay");
        const { assert!(RESCUE > 9, "ahead of robots and dolphins") };
    }

    #[test]
    fn a_boat_that_exists_goes_on_making_rounds() {
        assert!(!goes(14_000, false, true), "dolphins are worth more");
        assert!(goes(14_000, true, true) && goes(14_000, false, false));
        assert!(!goes(FETCH + 1, true, true), "too late to pay");
        // Four dolphins are escort enough for a boat that is paid for.
        let f = Fleet {
            dolphins: 4,
            ..Fleet::default()
        };
        assert!(escorted(f, true) && !escorted(Fleet { dolphins: 1, ..f }, true));
    }

    #[test]
    fn a_lost_control_centre_comes_back_first() {
        let f = Fleet {
            lab: true,
            wakes: true,
            robots: 9,
            siege: 1,
            dolphins: 3,
            ..Fleet::default()
        };
        assert_eq!(picks(f)[0], CONTROL);
        let price = |code, f| rank(code, Kind::Other, false, 3, true, f);
        assert_eq!(price(CONTROL, f), Some(LIFELINE));
        assert!(
            price(CONTROL, f) > price(JET, f),
            "jets waited for it before"
        );
        // It stands, there is hardly anybody to wake, or the rule is off.
        for g in [
            Fleet { control: true, ..f },
            Fleet { robots: 2, ..f },
            Fleet { wakes: false, ..f },
        ] {
            assert!(!asleep(g) && price(CONTROL, g) < Some(LIFELINE));
        }
    }

    #[test]
    fn commandos_come_with_the_robots_and_not_alone() {
        let f = Fleet {
            lab: true,
            control: true,
            thrifty: true,
            crowd: 60,
            dolphins: 24,
            commandos: 1,
            robots: 3,
            ..Fleet::default()
        };
        assert!(picks(f).contains(&COMMANDO), "two guard the beach");
        let f = Fleet { commandos: 2, ..f };
        assert!(!picks(f).contains(&COMMANDO) && !picks(f).contains(&TANYA));
        assert_eq!(rank(COMMANDO, Kind::Other, false, 3, true, f), Some(5));
        let wave = Fleet {
            robots: WAVE / 2,
            ..f
        };
        assert!(picks(wave).contains(&COMMANDO), "they lead the group");
        let beaten = Fleet {
            beaten: true,
            ..wave
        };
        assert!(!picks(beaten).contains(&COMMANDO), "decks come first");
        let old = Fleet {
            thrifty: false,
            ..f
        };
        assert!(picks(old).contains(&COMMANDO));
    }

    #[test]
    fn the_last_houses_call_for_robots_alone() {
        let f = Fleet {
            lab: true,
            control: true,
            landing_priority: true,
            crowd: 60,
            dolphins: 4,
            ..Fleet::default()
        };
        assert_eq!(picks(f), [ROBOT]);
        assert_eq!(rank(ROBOT, Kind::Other, false, 3, true, f), Some(9));
        assert!(
            picks(Fleet {
                landing_priority: false,
                ..f
            })
            .len()
                > 1
        );
        let blind = Fleet {
            control: false,
            ..f
        };
        assert_eq!(picks(blind), [CONTROL], "they need their centre");
    }

    #[test]
    fn a_crowd_that_beats_a_full_group_is_shelled_first() {
        assert!(!swamps(0, false) && !swamps(16, false) && swamps(20, false));
        assert!(!swamps(4, true) && swamps(8, true), "they won once");
    }

    #[test]
    fn whoever_was_thrown_back_builds_all_decks_first() {
        let f = Fleet {
            lab: true,
            control: true,
            fort: true,
            met: true,
            dolphins: 24,
            robots: 2,
            carriers: 3,
            ..Fleet::default()
        };
        assert!(!saves(f) && picks(f).contains(&ROBOT));
        let f = Fleet { beaten: true, ..f };
        assert!(saves(f) && !picks(f).contains(&ROBOT));
        assert!(picks(f).contains(&CARRIER));
        let done = Fleet {
            carriers: DECKS,
            ..f
        };
        assert!(!saves(done) && picks(done).contains(&ROBOT));
        // Nobody saves against a shore that is no fort any more.
        assert!(!saves(Fleet { fort: false, ..f }));
    }

    #[test]
    fn a_fort_is_shelled_before_anybody_lands() {
        let f = Fleet {
            lab: true,
            control: true,
            dolphins: 4,
            ..Default::default()
        };
        let first = |f: Fleet| {
            let mut w = wishes(f);
            w.sort_by_key(|x| std::cmp::Reverse(x.0));
            w[0].1
        };
        assert_eq!(first(f), ROBOT);
        assert_eq!(first(Fleet { fort: true, ..f }), CARRIER);
        // The water comes first, and four decks are enough.
        assert_eq!(
            first(Fleet {
                fort: true,
                dolphins: 2,
                ..f
            }),
            DOLPHIN
        );
        let full = Fleet {
            fort: true,
            carriers: 4,
            eye: true,
            ..f
        };
        assert_eq!(first(full), ROBOT);
    }

    #[test]
    fn ships_on_the_surface_meet_robots_before_the_lab() {
        let f = Fleet {
            foes: 2,
            hulls: 2,
            ..Default::default()
        };
        assert_eq!(picks(f), [CONTROL]);
        let f = Fleet { control: true, ..f };
        assert_eq!(picks(f), [ROBOT]);
        assert!(picks(Fleet { robots: 3, ..f }).is_empty());
        // Divers are left to the dolphins.
        assert!(picks(Fleet { hulls: 0, ..f }).is_empty());
        assert_eq!(deep(f), 0);
        assert_eq!(deep(Fleet { foes: 5, ..f }), 3);
    }

    #[test]
    fn a_nearly_finished_ship_is_launched() {
        assert!(yields(0) && yields(50));
        assert!(!yields(60) && !yields(100));
    }

    #[test]
    fn submarines_put_the_dolphins_before_the_big_gun() {
        let f = Fleet {
            lab: true,
            foes: 1,
            dolphins: 2,
            boats: true,
            boxes: 3,
            commandos: 1,
            ..Default::default()
        };
        assert!(picks(f).contains(&CANNON));
        let f = Fleet { first: true, ..f };
        assert!(!picks(f).contains(&CANNON));
        assert_eq!(wishes(f)[0], (243, DOLPHIN));
        assert!(picks(Fleet { dolphins: 6, ..f }).contains(&CANNON));
    }

    #[test]
    fn missiles_from_the_sea_call_for_a_cruiser_and_a_battery() {
        let f = Fleet {
            lab: true,
            dolphins: 2,
            sky: true,
            ..Default::default()
        };
        assert!(picks(f).contains(&CRUISER) && !picks(f).contains(&SAM));
        let f = Fleet {
            besieged: true,
            ..f
        };
        assert!(picks(f).contains(&SAM));
        assert!(!picks(Fleet { sams: 1, ..f }).contains(&SAM));
    }

    #[test]
    fn a_squad_under_siege_gets_a_second_control_centre() {
        let f = Fleet {
            lab: true,
            control: true,
            robots: 6,
            dolphins: 6,
            ..Default::default()
        };
        assert!(!picks(f).contains(&CONTROL));
        assert!(picks(Fleet { spare: true, ..f }).contains(&CONTROL));
    }

    #[test]
    fn derricks_behind_the_base_leave_the_trip_for_later() {
        assert!(pays(11_000, false) && !pays(11_000, true));
        assert!(pays(SPENT, true));
        assert!(!pays(FETCH + 1, false) && !pays(FETCH + 1, true));
    }

    #[test]
    fn a_held_destroyer_makes_room_for_the_boat() {
        assert!(steps_aside(7, 3, 9));
        assert!(!steps_aside(60, 3, 9), "nearly afloat");
        assert!(!steps_aside(7, 9, 9), "nothing better waits");
        assert!(!steps_aside(7, 5, 3));
    }

    #[test]
    fn the_first_crossing_follows_the_prior_until_the_shore_is_seen() {
        assert!(crosses(true, None, 0) && !crosses(false, None, 0));
        assert!(!crosses(true, Some(false), 0), "guns stand there");
        assert!(crosses(false, Some(true), 0), "an open shore");
        assert!(crosses(true, Some(false), 3), "they are over already");
        assert!(!crosses(false, Some(false), 3));
    }

    /// What a base with a war factory and a control centre, but no yard, still
    /// orders at frame 6,000 against a rival nobody has seen.
    fn rushed(
        who: (bool, &str),
        cash: i32,
        built: Option<&str>,
        switches: &[&str],
    ) -> Vec<&'static str> {
        let mode = crate::options::MatchMode::NavalWar;
        crossed(who, mode, cash, built, switches, None).expect("robots go first")
    }

    fn crossed(
        (human, country): (bool, &str),
        mode: crate::options::MatchMode,
        cash: i32,
        built: Option<&str>,
        switches: &[&str],
        shore: Option<bool>,
    ) -> Option<Vec<&'static str>> {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=ROBO\n[InfantryTypes]\n1=ENGINEER\n2=GHOST\n\
             [BuildingTypes]\n1=GACNST\n2=GAREFN\n3=GAPOWR\n4=GAPILE\n5=GAWEAP\n6=GAROBO\n7=GAYARD\n8=GAAIRC\n9=GATECH\n\
             [ROBO]\nStrength=180\nCost=600\n[ENGINEER]\nCost=500\nEngineer=yes\n[GHOST]\nCost=1000\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
             [GAREFN]\nStrength=900\nCost=2000\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\nPower=-50\n\
             [GAPOWR]\nStrength=750\nCost=800\nPower=200\n\
             [GAPILE]\nStrength=500\nCost=500\nFactory=InfantryType\n\
             [GAWEAP]\nStrength=1000\nCost=2000\nFactory=UnitType\n\
             [GAROBO]\nStrength=600\nCost=600\nPower=-100\n\
             [GAYARD]\nStrength=1000\nCost=1000\nNaval=yes\nFactory=UnitType\n\
             [GAAIRC]\nStrength=600\nCost=1000\nRadar=yes\n\
             [GATECH]\nStrength=500\nCost=2000\n",
        );
        let houses: Vec<_> = ["GACNST", "GAREFN", "GAPOWR", "GAPILE", "GAWEAP", "GAROBO"]
            .iter()
            .zip(0..)
            .map(|(code, i)| {
                serde_json::json!({"id":code,"type":code,"category":"building","x":5,"y":5 + 5 * i,"health":100})
            })
            .collect();
        let queue: Vec<_> = (built.iter())
            .map(|c| serde_json::json!({"type":c,"category":"building","state":"building","progress":40}))
            .collect();
        let v = serde_json::json!({"tick":375,"frame":6_000,"rally":[5,5],"units":[],"actions":[],
            "buildings":houses,"neutralBuildings":[],"production":queue,"enemies":[],"terrain":[],
            "players":[{"own":true,"name":"me","human":true},
                {"own":false,"name":"foe","country":country,"human":human}],
            "economy":{"credits":cash,"powerOutput":400,"powerDrain":150}});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = Opening::Island;
        intel.shore = shore;
        let mut policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        policy.sealed = true;
        policy.mode = mode;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        if !rush(&t) {
            return None;
        }
        let m = Investment::default();
        ["GAYARD", "GAAIRC", "GATECH", "ENGINEER", "GHOST"]
            .into_iter()
            .filter(|c| keeps(&t, &m, &Assessment::default(), c))
            .collect::<Vec<_>>()
            .into()
    }

    #[test]
    fn robots_go_first_only_where_the_enemy_builds_no_tanks() {
        use crate::options::MatchMode::{NavalWar, Standard};
        let first = |human, country, mode, switches: &[&str], shore| {
            crossed((human, country), mode, 900, None, switches, shore).is_some()
        };
        assert!(first(true, "Arabs", NavalWar, &[], None));
        assert!(
            !first(true, "Arabs", Standard, &[], None),
            "tanks over there"
        );
        assert!(!first(true, "Americans", NavalWar, &[], None));
        for country in ["Arabs", "Americans", "YuriCountry"] {
            for mode in [Standard, NavalWar] {
                for shore in [None, Some(true), Some(false)] {
                    assert_eq!(
                        first(false, country, mode, &[], shore),
                        first(true, country, mode, &[], shore),
                        "{country} {mode:?} {shore:?}"
                    );
                }
            }
        }
        assert!(!first(false, "Arabs", Standard, &[], None));
        assert!(first(false, "Arabs", Standard, &[], Some(true)));
        assert!(!first(
            false,
            "Arabs",
            Standard,
            &["--ablate", "shore-prior"],
            Some(true)
        ));
        assert!(!first(
            true,
            "Arabs",
            NavalWar,
            &["--ablate", "hover-start"],
            None
        ));
        // What the first robot saw decides from then on.
        assert!(first(true, "Arabs", NavalWar, &[], Some(true)));
        assert!(!first(true, "Arabs", NavalWar, &[], Some(false)));
        let blind = ["--ablate", "hover-scout"];
        assert!(first(true, "Arabs", NavalWar, &blind, Some(false)));
    }

    #[test]
    fn an_early_crossing_spends_what_the_factory_leaves_over() {
        let bot = (true, "Arabs");
        assert_eq!(rushed(bot, 2_500, None, &[]), ["GAYARD", "ENGINEER"]);
        assert_eq!(rushed(bot, 900, None, &[]), ["ENGINEER"], "robots first");
        // A yard that is begun is finished with the money that comes in.
        assert_eq!(
            rushed(bot, 100, Some("GAYARD"), &[]),
            ["GAYARD", "ENGINEER"]
        );
        let off = ["--ablate", "rush-surplus", "--ablate", "rush-wells"];
        assert!(rushed(bot, 2_500, None, &off).is_empty());
        assert_eq!(
            rushed((false, "Arabs"), 2_500, None, &[]),
            rushed(bot, 2_500, None, &[])
        );
    }

    #[test]
    fn a_soviet_shore_is_expected_to_send_conscripts() {
        assert!(likely_horde(true, None), "nothing seen yet");
        assert!(likely_horde(true, Some(false)));
        assert!(!likely_horde(true, Some(true)), "the camp is empty");
        assert!(!likely_horde(false, None), "no conscripts over there");
    }

    #[test]
    fn the_storm_waits_for_the_boat() {
        assert!(!affords(false, 3, 2_000));
        assert!(affords(true, 3, 2_000) && affords(false, 0, 2_000));
        assert!(affords(false, 3, 4_000), "enough for both");
    }

    #[test]
    fn a_lone_boat_waits_until_the_sea_is_quiet() {
        assert!(
            !quiet(LULL.0 - 1, None),
            "the first submarines are on their way"
        );
        assert!(quiet(LULL.0, None));
        assert!(!quiet(20_000, Some(20_000 - LULL.1 + 1)));
        assert!(quiet(20_000, Some(20_000 - LULL.1)));
    }

    #[test]
    fn dolphins_open_a_fort_before_the_decks_come() {
        let f = Fleet {
            lab: true,
            control: true,
            dolphins: 6,
            fort: true,
            shells: true,
            ..Default::default()
        };
        assert!(saves(f) && picks(f)[0] == DOLPHIN);
        let f = Fleet {
            dolphins: SHELLS,
            ..f
        };
        assert!(!saves(f) && picks(f).contains(&CARRIER));
        let f = Fleet { shells: false, ..f };
        assert!(saves(f), "without them the decks go first");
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
