//! Men who lie down before the tanks arrive. A rifleman or a man with missiles
//! is worth something against a tank only while he lies, and lying down takes
//! sixty frames. Fifteen of them once walked from place to place in front of
//! the yard until six tanks had run over most of them. When the ranks close,
//! each man near the threatened house therefore gets one place on the side of
//! the column, digs in there at once and stays until the ranks open again.
use super::*;
use crate::{
    execute::{Intent, Plan},
    knowledge::{PostureUnit, posture_unit},
    world::text,
};
use std::collections::BTreeSet;

/// Cells around the house from which men come to the trench. The others walk
/// with the army first.
const NEAR: i32 = 16;
/// Frames for lying down or getting up. Another order in between turns him
/// around again.
const TURN: u32 = 64;
/// Squared cells between two places, so that no shell hits two men.
const GAP: i32 = 4;
/// Cells that a tank drives while a man lies down.
const DRIVE: i32 = 4;
/// Cells of a place from the middle of the house: nearer than this the men
/// stand in the way of the builders, farther out nobody covers the house.
const RIM: (i32, i32) = (3, 9);
/// Squared cells to an enemy at which a man who lies on a wrong place stays.
const HOLD: i32 = 144;
/// Frames without anybody in range, with the fight that many cells from the
/// house, after which a man looks for another place, and frames for that.
const BORED: u32 = 96;
const FIGHT: i32 = 14;
const SHIFT: u32 = 480;

#[derive(Default)]
pub(super) struct Trench {
    /// The house and the place of each man in front of it.
    house: Option<Cell>,
    posts: BTreeMap<String, Cell>,
    /// The side for which these places were chosen.
    side: Option<Cell>,
    /// When each man was last told to lie down or get up.
    turned: BTreeMap<String, u32>,
    /// Since when nobody has been in the range of a man, although the fight is
    /// close, and until when he looks for a better place.
    bored: BTreeMap<String, u32>,
    moving: BTreeMap<String, u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Toggle,
    Walk,
    Stay,
}

/// `foe` is the way in squared cells to the next enemy on the ground, `reach`
/// the range of the man in cells once he lies, `since` the time since he turned.
/// `moves` says that he changes his place because nobody came into his range.
fn act(
    dug: bool,
    there: bool,
    foe: Option<i32>,
    reach: i32,
    since: Option<u32>,
    moves: bool,
) -> Act {
    let within = |d: i32| foe.is_some_and(|f| f <= d);
    let close = if moves { reach } else { reach + DRIVE };
    if since.is_some_and(|f| f < TURN) {
        return Act::Stay;
    }
    match dug {
        true if there || within(HOLD) && !moves => Act::Stay,
        true if within(reach * reach) => Act::Stay,
        true => Act::Toggle,
        false if there || within(close * close) => Act::Toggle,
        false => Act::Walk,
    }
}

/// Whether the column comes from another side now.
fn turned(middle: Cell, old: Cell, new: Cell) -> bool {
    let (a, b) = (
        (old.0 - middle.0, old.1 - middle.1),
        (new.0 - middle.0, new.1 - middle.1),
    );
    let dot = i64::from(a.0 * b.0 + a.1 * b.1);
    let size = i64::from(old.d(middle)) * i64::from(new.d(middle));
    // More than about forty-five degrees.
    dot <= 0 || 2 * dot * dot < size
}

/// The best free place for a man who shoots `reach` cells far. The rifles lie
/// in front of the missiles, both between the house and the column.
fn place(
    middle: Cell,
    toward: Cell,
    reach: i32,
    taken: &BTreeMap<String, Cell>,
    free: impl Fn(Cell) -> bool,
) -> Option<Cell> {
    let far = middle.d(toward).isqrt().max(1);
    let ideal = if reach > 6 { 5 } else { 7 };
    let mut best: Option<((i32, i32), Cell)> = None;
    for x in -RIM.1..=RIM.1 {
        for y in -RIM.1..=RIM.1 {
            let p = Cell(middle.0 + x, middle.1 + y);
            let d = p.d(middle).isqrt();
            let ahead = (x * (toward.0 - middle.0) + y * (toward.1 - middle.1)) / far;
            if d < RIM.0 || d > RIM.1 || 2 * ahead < d {
                continue;
            }
            let score = (4 * (d - ideal).abs() + (d - ahead), p.d(toward));
            if best.is_none_or(|b| (score, p) < b)
                && taken.values().all(|q| q.d(p) >= GAP)
                && free(p)
            {
                best = Some((score, p));
            }
        }
    }
    best.map(|b| b.1)
}

impl Trench {
    pub(super) fn holds(&self, id: &str) -> bool {
        self.posts.contains_key(id)
    }
}

impl Commander {
    /// Runs before all other orders to these men.
    pub fn dig_in<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        let line = (self.ranks.front()).filter(|_| {
            t.policy.knobs.on("dig-in")
                // A yard on wheels needs its guards on their feet.
                && t.w.bases.iter().any(|b| t.book.kind(b.code) == Kind::ConYard)
        });
        let now = t.w.frame;
        let s = &mut self.trench;
        let alive: BTreeSet<&str> = t.ids.units.values().map(|u| u.id).collect();
        s.posts.retain(|id, _| alive.contains(id.as_str()));
        s.turned
            .retain(|id, f| alive.contains(id.as_str()) && now.saturating_sub(*f) < 4 * TURN);
        s.bored.retain(|id, _| s.posts.contains_key(id));
        s.moving.retain(|_, until| *until > now);
        let side = line.map(|l| l.1);
        let aside = match (line, s.side) {
            (Some((house, new)), Some(old)) => turned(house, old, new),
            _ => true,
        };
        if s.house != line.map(|l| l.0) || aside {
            s.house = line.map(|l| l.0);
            s.side = side;
            s.posts.clear();
        }
        let middle = line.map(|(house, toward)| {
            let size = (t.w.bases.iter())
                .find(|b| b.pos == house)
                .map_or((2, 2), |b| t.book.profile(*b).footprint);
            (Cell(house.0 + size.0 / 2, house.1 + size.1 / 2), toward)
        });
        let foes: Vec<Cell> = (t.intel.targets.iter())
            .filter(|e| e.enemy && !e.stats.air && !e.stats.building && !e.miner && e.danger > 0)
            .map(|e| e.center())
            .collect();
        // The part of the fight at this house.
        let fight = middle.and_then(|(m, _)| {
            let near = foes.iter().filter(|p| p.d(m) <= FIGHT * FIGHT);
            let (n, x, y) = near.fold((0, 0, 0), |s, p| (s.0 + 1, s.1 + p.0, s.2 + p.1));
            (n > 0).then(|| Cell(x / n, y / n))
        });
        for (&id, &u) in &t.ids.units {
            if !matches!(
                posture_unit(u.code),
                Some(PostureUnit::Rifle | PostureUnit::Ggi)
            ) || a.occupied.contains(&id)
                || t.ids.slot_only(id)
            {
                continue;
            }
            let dug = u.raw["deployed"] == true;
            let since = s.turned.get(u.id).map(|&f| now.saturating_sub(f));
            let toggle = || t.w.actions(u).find(|x| text(x, "kind") == "deploy");
            let Some((middle, toward)) = middle else {
                // The ranks are open again. Whoever still lies gets up.
                if let Some(age) = since
                    && (dug || age < TURN)
                {
                    a.occupied.insert(id);
                    if age >= TURN
                        && let Some(x) = toggle()
                    {
                        s.turned.insert(u.id.to_owned(), now);
                        out.push((179, Intent::Offered(x)));
                    }
                }
                continue;
            };
            let reach = (t.book.profile(u).deployed.range / 256).max(1);
            let foe = foes.iter().map(|p| p.d(u.pos)).min();
            let free = |p: Cell| {
                (t.map.walk(p) || !t.map.has_terrain())
                    && !t.map.obstruction(p)
                    && !a.positions.contains_key(&p)
                    && !t.w.ores.iter().any(|o| o.0 == p)
            };
            let useful = foe.is_some_and(|f| f <= reach * reach);
            if !dug || useful || fight.is_none() {
                s.bored.remove(u.id);
            } else if now.saturating_sub(*s.bored.entry(u.id.to_owned()).or_insert(now)) >= BORED
                && let Some(at) = fight
            {
                s.bored.remove(u.id);
                s.posts.remove(u.id);
                if let Some(p) = place(middle, at, reach, &s.posts, free) {
                    s.posts.insert(u.id.to_owned(), p);
                    s.moving.insert(u.id.to_owned(), now + SHIFT);
                    a.events.push("trench_shift");
                }
            }
            let post = match s.posts.get(u.id) {
                Some(&p) => p,
                None if u.pos.d(middle) > NEAR * NEAR => continue,
                None => {
                    let Some(p) = place(middle, toward, reach, &s.posts, free) else {
                        continue;
                    };
                    s.posts.insert(u.id.to_owned(), p);
                    p
                }
            };
            a.occupied.insert(id);
            // Men who lie keep their record, or nobody would wake them up.
            if dug && since.is_none_or(|f| f >= 2 * TURN) {
                s.turned.insert(u.id.to_owned(), now.saturating_sub(TURN));
            }
            let moves = s.moving.contains_key(u.id);
            match act(dug, u.pos.d(post) <= 1, foe, reach, since, moves) {
                Act::Stay => {}
                Act::Toggle => {
                    if let Some(x) = toggle() {
                        s.turned.insert(u.id.to_owned(), now);
                        a.events.push("trench_turn");
                        out.push((244, Intent::Offered(x)));
                    }
                }
                Act::Walk => {
                    if u.raw["moving"] != true || now % 96 < 16 {
                        out.push((200, Intent::Route(u, post, false)));
                    }
                }
            }
        }
        if !s.posts.is_empty() {
            a.events.push("trench");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn he_lies_down_in_his_place_or_when_the_tanks_are_close() {
        let still = |dug, there, foe, reach, since| act(dug, there, foe, reach, since, false);
        assert_eq!(still(false, false, None, 8, None), Act::Walk);
        assert_eq!(still(false, true, None, 8, None), Act::Toggle);
        assert_eq!(still(false, false, Some(144), 8, None), Act::Toggle);
        assert_eq!(still(false, false, Some(145), 8, None), Act::Walk);
        assert_eq!(still(false, false, Some(100), 5, None), Act::Walk);
        assert_eq!(still(true, true, None, 8, None), Act::Stay, "he waits");
        // Another order would turn him around again.
        let fresh = Some(TURN - 1);
        assert_eq!(still(false, true, Some(9), 8, fresh), Act::Stay);
        assert_eq!(still(false, true, Some(9), 8, Some(TURN)), Act::Toggle);
        // His house fell: he gets up, but not in front of the tanks.
        assert_eq!(still(true, false, Some(HOLD), 8, None), Act::Stay);
        assert_eq!(still(true, false, Some(HOLD + 1), 8, None), Act::Toggle);
        assert_eq!(still(true, false, None, 8, None), Act::Toggle);
        // Nobody came into his range: he goes where the fight is.
        assert_eq!(act(true, false, Some(HOLD), 8, None, true), Act::Toggle);
        assert_eq!(act(false, false, Some(HOLD), 8, None, true), Act::Walk);
        assert_eq!(act(false, false, Some(64), 8, None, true), Act::Toggle);
        assert_eq!(act(true, false, Some(64), 8, None, true), Act::Stay);
    }

    #[test]
    fn a_new_side_of_the_house_needs_new_places() {
        let middle = Cell(50, 50);
        assert!(!turned(middle, Cell(64, 50), Cell(63, 55)));
        assert!(turned(middle, Cell(64, 50), Cell(50, 36)), "from the north");
        assert!(turned(middle, Cell(64, 50), Cell(36, 50)));
    }

    #[test]
    fn places_lie_apart_between_the_house_and_the_column() {
        let (middle, toward) = (Cell(50, 50), Cell(80, 50));
        let mut taken = BTreeMap::new();
        for i in 0..14 {
            let reach = if i % 2 == 0 { 8 } else { 5 };
            let p = place(middle, toward, reach, &taken, |_| true).unwrap();
            assert!(p.0 > middle.0, "{p:?}");
            assert!(p.d(middle) <= RIM.1 * RIM.1 + 2 * RIM.1);
            assert!(taken.values().all(|q| p.d(*q) >= GAP));
            taken.insert(i.to_string(), p);
        }
        let first = place(middle, toward, 8, &BTreeMap::new(), |_| true).unwrap();
        let rifle = place(middle, toward, 5, &BTreeMap::new(), |_| true).unwrap();
        assert!(rifle.d(toward) < first.d(toward), "rifles in front");
        assert_eq!(place(middle, toward, 8, &taken, |_| false), None);
    }

    /// The orders to a man with missiles at this column, in front of a yard at
    /// column fifty while a column of tanks comes from the east.
    fn orders(x: i32, dug: bool, closed: bool, options: &[&str]) -> Vec<String> {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=GGI\n[GGI]\nCost=400\nStrength=100\nSpeed=3\nDeployer=yes\nDeployFire=yes\n\
             Primary=Gun\nSecondary=Missile\n[Gun]\nDamage=15\nROF=20\nRange=4\nWarhead=W\n\
             [Missile]\nDamage=40\nROF=40\nRange=8\nWarhead=W\n[W]\n\
             Verses=20%,20%,20%,100%,50%,100%,10%,10%,10%,100%,100%\n\
             [BuildingTypes]\n1=GACNST\n[GACNST]\nConstructionYard=yes\nFoundation=4x4",
        );
        let v = serde_json::json!({"tick":600,"frame":9600,"rally":[50,50],"terrain":[],"neutralBuildings":[],
            "units":[{"id":"g","type":"GGI","category":"infantry","x":x,"y":52,"health":100,"deployed":dug,"moving":false}],
            "buildings":[{"id":"y","type":"GACNST","category":"building","x":50,"y":50,"health":100}],
            "enemies":[],"maxOrdersPerStep":64,"production":[],
            "actions":[{"id":"down","kind":"deploy","unit":"g"}],
            "economy":{"credits":900,"powerOutput":100,"powerDrain":50}});
        let w = World::read(&v).unwrap();
        let options = crate::options::Options::parse(options.iter().map(|&x| x.into()));
        let policy = options.unwrap().policy;
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let intel = crate::strategic::Intel::read(&w, &book, policy);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let mut c = Commander::default();
        if closed {
            c.ranks = ranks::Ranks::facing(Cell(50, 50), Cell(80, 52));
        } else {
            // He dug in for the last column.
            c.trench.turned.insert("g".to_owned(), 9_600 - TURN);
        }
        let mut out = Plan::new();
        let mut a = Activity::default();
        c.dig_in(&t, &mut a, &mut out);
        let named = out.into_iter().map(|(_, o)| match o {
            Intent::Offered(x) => text(x, "kind").to_owned(),
            Intent::Route(_, p, _) => format!("walk {} {}", p.0, p.1),
            _ => "else".to_owned(),
        });
        named.collect()
    }

    #[test]
    fn he_gets_one_order_at_a_time() {
        assert_eq!(orders(64, false, true, &[]), ["walk 55 52"], "to his place");
        assert_eq!(orders(55, false, true, &[]), ["deploy"]);
        assert!(orders(55, true, true, &[]).is_empty(), "he lies there");
        assert!(orders(80, false, true, &[]).is_empty(), "with the army");
        // The column is gone.
        assert_eq!(orders(55, true, false, &[]), ["deploy"]);
        assert!(orders(55, false, false, &[]).is_empty());
        let off = ["--ablate", "dig-in"];
        assert!(orders(55, false, true, &off).is_empty());
    }
}
