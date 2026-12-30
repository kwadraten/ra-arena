use buro_protocol::Sample;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
pub fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}
/// A single sighting is not proof of a duel. Match by owner so that a
/// defeated player's memory cannot justify a raid on a different base.
pub(crate) fn sole_rival(players: &[serde_json::Value], owner: &str) -> bool {
    let mut live = players
        .iter()
        .filter(|p| p["own"] == false && p["defeated"] != true);
    live.next()
        .is_some_and(|p| text(p, "name") == owner && !owner.is_empty())
        && live.next().is_none()
}

pub fn num(v: &Value, key: &str) -> Option<i32> {
    i32::try_from(v[key].as_i64()?).ok()
}
/// The current head is excluded from the extra count. A queued-only row
/// describes its own copies and has no additional head.
pub(crate) fn production_count(row: &Value) -> usize {
    let n = num(row, "queued").unwrap_or(0).clamp(0, 8192) as usize;
    if row["state"] == "queued" {
        n.max(1)
    } else {
        1 + n
    }
}
fn coord(v: &Value) -> Option<i32> {
    axis(v.as_i64()?.try_into().ok()?)
}
fn axis(n: i32) -> Option<i32> {
    (0..512).contains(&n).then_some(n)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cell(pub i32, pub i32);
impl Cell {
    pub fn sample(row: &Sample) -> Option<Self> {
        Some(Self(axis(row.x?)?, axis(row.y?)?))
    }

    pub fn at(v: &Value) -> Option<Self> {
        Some(Self(coord(&v["x"])?, coord(&v["y"])?))
    }
    pub fn d(self, b: Self) -> i32 {
        (self.0 - b.0).pow(2) + (self.1 - b.1).pow(2)
    }
}
pub fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// An alias of the referee, or an order that the client spells out itself.
fn order(s: &str) -> bool {
    valid(s) || s.len() <= 96 && s.starts_with("r:") && s[2..].split(':').all(valid)
}

#[derive(Clone, Copy)]
pub struct Object<'a> {
    pub id: &'a str,
    pub code: &'a str,
    pub pos: Cell,
    pub category: &'a str,
    pub hp: Option<i32>,
    pub raw: &'a Value,
}
impl Object<'_> {
    /// Current own-cargo observation. Missing fields do not mean an empty
    /// vehicle. A manifest counts passengers, not the space they consume.
    pub(crate) fn occupants(self) -> Option<i32> {
        let listed = self.raw["passengers"]
            .as_array()
            .and_then(|v| i32::try_from(v.len()).ok());
        match num(self.raw, "occupants") {
            Some(n) => (n >= 0 && listed.is_none_or(|v| v == n)).then_some(n),
            None => listed,
        }
    }

    /// Whether the unit really goes for this target. Whoever breaks off for a
    /// repair keeps the target in mind but stands on guard, and then it neither
    /// drives up nor fires.
    pub(crate) fn pursues(self, id: &str) -> bool {
        text(self.raw, "target") == id
            && !(matches!(text(self.raw, "mission"), "Guard" | "Area_Guard" | "Sleep")
                && self.raw["targetInRange"] == false)
    }

    /// A route is already running only while the public view confirms the
    /// move, its destination and actual motion. A stopped unit may retry.
    pub(crate) fn destination(self) -> Option<Cell> {
        if self.raw["moving"] != true || text(self.raw, "mission") != "Move" {
            return None;
        }
        Some(Cell(
            coord(&self.raw["destinationX"])?,
            coord(&self.raw["destinationY"])?,
        ))
    }

    pub(crate) fn moving_to(self, goal: Cell) -> bool {
        self.destination() == Some(goal)
    }

    pub fn can(self, kind: &str) -> bool {
        list(self.raw, "capabilities").iter().any(|s| s == kind)
    }
}
pub struct World<'a> {
    pub tick: u32,
    pub frame: u32,
    pub rally: Cell,
    pub home: Cell,
    pub cash: Option<i32>,
    pub surplus: Option<i32>,
    pub units: Vec<Object<'a>>,
    pub bases: Vec<Object<'a>>,
    pub targets: BTreeMap<&'a str, Object<'a>>,
    pub hostile: BTreeSet<&'a str>,
    pub offers: Vec<&'a Value>,
    pub by_actor: BTreeMap<&'a str, Vec<&'a Value>>,
    pub ores: Vec<(Cell, bool)>,
    /// Public sample order, including rows with absent or out-of-range cells.
    /// Use samples() to iterate valid positions.
    pub terrain: Vec<Sample>,
    pub view: &'a Value,
    pub limit: usize,
    /// The view has room for 384 orders at a target, and the oldest units take
    /// theirs first. Once it is full, a missing order says nothing about what a
    /// unit may shoot at.
    pub rationed: bool,
}
/// Orders at a target from which on the view counts as full.
const ROOM: usize = 380;
pub fn bad(s: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s)
}
impl<'a> World<'a> {
    #[cfg(test)]
    pub fn read(v: &'a Value) -> io::Result<Self> {
        Self::from_observation(v, Sample::from_view(v)?)
    }

    pub fn samples(&self) -> impl Iterator<Item = (Cell, &Sample)> {
        self.terrain
            .iter()
            .filter_map(|row| Some((Cell::sample(row)?, row)))
    }

    pub fn from_observation(v: &'a Value, terrain: Vec<Sample>) -> io::Result<Self> {
        let number = |k| {
            num(v, k)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| bad("invalid clock or limit"))
        };
        let tick = number("tick")?;
        let frame = number("frame")?;
        let limit = if v.get("maxOrdersPerStep").is_none() {
            1
        } else {
            number("maxOrdersPerStep")?.min(128) as usize
        };
        let r = &v["rally"];
        let rally = coord(&r[0])
            .zip(coord(&r[1]))
            .map(|(x, y)| Cell(x, y))
            .ok_or_else(|| bad("invalid rally"))?;
        for key in [
            "units",
            "buildings",
            "actions",
            "enemies",
            "neutralBuildings",
            "production",
        ] {
            if !v[key].is_array() {
                return Err(bad("missing observation array"));
            }
        }
        let mut seen = BTreeSet::new();
        let mut objects = |key| -> io::Result<Vec<Object<'a>>> {
            list(v, key)
                .iter()
                .map(|raw| {
                    let id = text(raw, "id");
                    if !valid(id) || !seen.insert(id) {
                        return Err(bad("invalid object alias"));
                    }
                    Ok(Object {
                        id,
                        code: text(raw, "type"),
                        pos: Cell::at(raw).ok_or_else(|| bad("invalid cell"))?,
                        category: text(raw, "category"),
                        hp: num(raw, "health").filter(|n| (0..=100).contains(n)),
                        raw,
                    })
                })
                .collect()
        };
        let units = objects("units")?;
        let bases = objects("buildings")?;
        let enemies = objects("enemies")?;
        let hostile = enemies.iter().map(|o| o.id).collect();
        let targets = enemies
            .into_iter()
            .chain(objects("neutralBuildings")?)
            .map(|o| (o.id, o))
            .collect();
        let home = bases
            .iter()
            .find(|u| crate::knowledge::YARD_CODES.contains(&u.code))
            .or(bases.first())
            .or_else(|| {
                units
                    .iter()
                    .find(|u| crate::knowledge::MCV_CODES.contains(&u.code))
            })
            .or(units.first())
            .map_or(rally, |b| b.pos);
        let mut by_actor: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut offers = vec![];
        let mut ids = BTreeSet::new();
        for a in list(v, "actions") {
            let id = text(a, "id");
            if !order(id) || !ids.insert(id) {
                return Err(bad("invalid action ID"));
            }
            let actor = text(a, "unit");
            if actor.is_empty() {
                offers.push(a);
            } else {
                by_actor.entry(actor).or_default().push(a);
            }
        }
        let mut ores: Vec<_> = terrain
            .iter()
            .filter(|c| c.kind == Some(5))
            .filter_map(|c| Some((Cell::sample(c)?, c.gems)))
            .collect();
        // A legal nearby harvest may be the final sample in a crowded view.
        // Keep the full public observation, with logarithmic point queries.
        ores.sort_unstable();
        ores.dedup_by_key(|p| p.0);
        let aimed = list(v, "actions")
            .iter()
            .filter(|a| a["target"].is_string());
        let rationed = aimed.count() >= ROOM;
        let e = &v["economy"];
        Ok(Self {
            frame,
            tick,
            rally,
            home,
            cash: num(e, "credits"),
            surplus: num(e, "powerOutput")
                .zip(num(e, "powerDrain"))
                .and_then(|(a, b)| a.checked_sub(b)),
            units,
            bases,
            targets,
            hostile,
            offers,
            by_actor,
            ores,
            terrain,
            view: v,
            limit,
            rationed,
        })
    }
    pub fn actions(&self, u: Object) -> impl Iterator<Item = &'a Value> + '_ {
        self.by_actor.get(u.id).into_iter().flatten().copied()
    }
    /// An unload offer can disappear while a multi-passenger exit is still
    /// in progress. Prefer current own-cargo evidence, retaining legacy hints.
    pub fn loaded(&self, o: Object) -> bool {
        num(o.raw, "occupants").is_some_and(|n| n > 0)
            || !list(o.raw, "passengers").is_empty()
            || self.actions(o).any(|a| a["kind"] == "unload")
            || text(o.raw, "mode") == "repair"
    }
    pub fn ore_at(&self, p: Cell) -> Option<bool> {
        self.ores
            .binary_search_by_key(&p, |e| e.0)
            .ok()
            .map(|i| self.ores[i].1)
    }
    pub fn count(&self, codes: &[&str]) -> usize {
        self.bases
            .iter()
            .chain(&self.units)
            .filter(|u| codes.contains(&u.code))
            .count()
    }
    /// Count owned objects whose codes are in an owned catalog list. Used to
    /// query a borrowed [`crate::rules::Catalog`] slice without copying.
    pub fn count_codes(&self, codes: &[String]) -> usize {
        self.bases
            .iter()
            .chain(&self.units)
            .filter(|u| codes.iter().any(|c| c.as_str() == u.code))
            .count()
    }
    /// Use the public roster only while at least two rivals remain.
    pub(crate) fn multiple_rivals(&self) -> bool {
        let players = list(self.view, "players");
        self.view["allies"].is_array()
            && list(self.view, "allies").is_empty()
            && players.iter().any(|p| p["own"] == true)
            && players
                .iter()
                .filter(|p| p["own"] == false && p["defeated"] == false)
                .nth(1)
                .is_some()
    }
    pub fn enemy(&self, id: &str) -> bool {
        self.hostile.contains(id)
    }
    /// Ground vehicles never share a cell in the open. Several of them in one
    /// are parked inside a factory whose gate is blocked. They neither drive
    /// nor fight, yet counted as an army they would hold back every attack.
    /// One of them stays, because the first in the queue may get out.
    pub fn unpack(&mut self, flies: impl Fn(Object<'a>) -> bool) -> usize {
        let mut cells = BTreeSet::new();
        let packed = self
            .targets
            .values()
            .filter(|o| self.hostile.contains(o.id) && o.category == "vehicle" && !flies(**o))
            .filter(|o| !cells.insert(o.pos))
            .map(|o| o.id)
            .collect::<Vec<_>>();
        for id in &packed {
            self.targets.remove(id);
            self.hostile.remove(id);
        }
        packed.len()
    }
}

#[cfg(test)]
mod roster {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_visible_opponent_does_not_make_a_duel() {
        let red = json!({"own":false,"name":"red"});
        let mut blue = json!({"own":false,"name":"blue"});
        assert!(!sole_rival(&[], "red"));
        assert!(!sole_rival(std::slice::from_ref(&red), "blue"));
        assert!(!sole_rival(&[red.clone(), blue.clone()], "red"));
        blue["defeated"] = json!(true);
        assert!(sole_rival(&[red, blue], "red"));
    }
}

#[cfg(test)]
mod orders {
    use super::order;

    #[test]
    fn spelled_out_orders_pass_and_broken_ones_do_not() {
        for ok in ["a12", "place-3", "r:260:place:GAAIRC:58:107"] {
            assert!(order(ok), "{ok}");
        }
        for bad in ["", "r:", "r:1::2", "a:1", "r:1:pl ace", "r:1:é"] {
            assert!(!order(bad), "{bad}");
        }
    }
}

#[cfg(test)]
mod packed {
    use super::*;

    fn view(enemies: serde_json::Value) -> serde_json::Value {
        serde_json::json!({"tick":1,"frame":9000,"rally":[5,5],"units":[],"buildings":[],"actions":[],
            "enemies":enemies,"neutralBuildings":[],"production":[],"terrain":[]})
    }

    #[test]
    fn a_route_holds_only_while_the_current_move_is_confirmed() {
        use serde_json::json;
        let mut v = view(json!([]));
        v["units"] = json!([{"id":"v","category":"vehicle","type":"HTK","x":20,"y":25,
            "moving":true,"mission":"Move","destinationX":22,"destinationY":25}]);
        let moving = |v: &Value, goal| World::read(v).unwrap().units[0].moving_to(goal);
        let goal = Cell(22, 25);
        assert!(moving(&v, goal));
        assert!(!moving(&v, Cell(23, 25)));
        for (field, value) in [
            ("moving", json!(false)),
            ("mission", json!("Guard")),
            ("destinationX", json!(null)),
            ("destinationY", json!(512)),
        ] {
            let mut changed = v.clone();
            changed["units"][0][field] = value;
            assert!(!moving(&changed, goal), "{field}");
        }
    }

    #[test]
    fn a_temporary_unload_gap_does_not_empty_a_transport() {
        use serde_json::json;
        // The manifest counts riders even if one of them occupies two seats.
        for (count, passengers, want, loaded) in [
            (json!(2), json!(["e", "d"]), Some(2), true),
            (json!(1), json!(null), Some(1), true),
            (json!(null), json!(["e"]), Some(1), true),
            (json!(0), json!([]), Some(0), false),
            (json!(null), json!(null), None, false),
            (json!(0), json!(["e"]), None, true),
            (json!(-1), json!(null), None, false),
        ] {
            let mut v = view(json!([]));
            v["units"] = json!([{"id":"v","category":"vehicle","type":"HTK","x":20,"y":25,"occupants":count,"passengers":passengers}]);
            if want == Some(2) {
                v["units"][0]["passengerSizeUsed"] = json!(3);
            }
            let w = World::read(&v).unwrap();
            assert_eq!(w.units[0].occupants(), want, "{count} {passengers}");
            assert_eq!(w.loaded(w.units[0]), loaded, "{count} {passengers}");
        }
    }

    #[test]
    fn a_blocked_factory_holds_no_army() {
        let car = |id, code, category, x| serde_json::json!({"id":id,"type":code,"category":category,"x":x,"y":98,"health":100,"owner":"foe"});
        let v = view(serde_json::json!([
            car("e1", "MTNK", "vehicle", 80),
            car("e2", "MTNK", "vehicle", 80),
            car("e3", "HARV", "vehicle", 80),
            car("e4", "MTNK", "vehicle", 81),
            // Three soldiers do fit into a cell, and aircraft cross it.
            car("e5", "E1", "infantry", 82),
            car("e6", "E1", "infantry", 82),
            car("e7", "ZEP", "vehicle", 83),
            car("e8", "ZEP", "vehicle", 83),
        ]));
        let mut w = World::read(&v).unwrap();
        assert_eq!(w.unpack(|o| o.code == "ZEP"), 2);
        assert_eq!(
            w.targets.keys().copied().collect::<Vec<_>>(),
            ["e1", "e4", "e5", "e6", "e7", "e8"]
        );
        assert!(!w.enemy("e2") && w.enemy("e1"));
        assert_eq!(w.unpack(|_| false), 1, "the second airship");
    }
}
