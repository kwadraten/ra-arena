//! A shipyard can only be placed on water that somebody has seen. The base sees
//! seven cells, and the shore may lie eight cells from it. In one match a dog
//! happened to walk along that shore, and the yard stood at 5,400. In another
//! with the same start the dog was dead, 5,000 credits lay idle, and the yard
//! stood at 13,800, when the first dreadnought had already opened fire.
use super::{busy, landing::afar};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::Role,
    world::{Cell, Object},
};
use ares_tasks::Actor;

/// Cells around home in which a yard belongs.
const NEAR: i32 = 16;
/// Cells that a soldier sees for certain.
const SIGHT: i32 = 4;
/// Frames for one walk. A soldier crosses the whole circle in this time.
const LEG: u32 = 900;

#[derive(Default)]
pub(super) struct Strand {
    walk: Option<(Actor, Cell, u32)>,
}

/// Whether there is ground beside this cell that nobody has seen.
fn dark(t: &Turn, p: Cell) -> bool {
    [(0, 1), (1, 0), (0, -1), (-1, 0)].iter().any(|(x, y)| {
        let q = Cell(p.0 + x * SIGHT, p.1 + y * SIGHT);
        t.map.in_playfield(q) && !t.map.has_observed_terrain(q)
    })
}

/// The next place to look from.
fn edge(t: &Turn, from: Cell) -> Option<Cell> {
    let home = t.w.home;
    (-NEAR..=NEAR)
        .flat_map(|x| (-NEAR..=NEAR).map(move |y| Cell(home.0 + x, home.1 + y)))
        .filter(|&c| !afar(c, home, NEAR) && t.map.land_reachable(c) && !t.map.obstruction(c))
        .filter(|&c| dark(t, c))
        .min_by_key(|&c| (c.d(home).isqrt() * 2 + c.d(from).isqrt(), c))
}

impl Strand {
    pub(super) fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("shore-walk") || !crate::economy::harbour::grounded(t) {
            self.walk = None;
            return;
        }
        let walkers = |id: &Actor, u: &Object| {
            u.category == "infantry"
                && !t.book.has_role(u.code, Role::Engineer)
                && u.can("march")
                && !busy(*id, *u, tasks, out)
        };
        let kept = self.walk.filter(|&(id, p, since)| {
            t.w.frame.saturating_sub(since) < LEG
                && dark(t, p)
                && t.ids.units.get(&id).is_some_and(|u| walkers(&id, u))
        });
        let next = || {
            let (&id, &u) = (t.ids.units.iter())
                .filter(|(id, u)| walkers(id, u) && !afar(u.pos, t.w.home, NEAR * 2))
                // The fastest one is back first.
                .max_by_key(|(id, u)| (t.book.profile(**u).speed, std::cmp::Reverse(**id)))?;
            Some((id, edge(t, u.pos)?, t.w.frame))
        };
        self.walk = kept.or_else(next);
        if let Some((id, p, _)) = self.walk
            && let Some(&u) = t.ids.units.get(&id)
        {
            tasks.occupied.insert(id);
            tasks.events.push("strand_walk");
            out.push((236, Intent::Route(u, p, false)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Who is sent where from a base whose shore begins at x = 14, when the
    /// ground has been seen up to this column. The yard finds `sites` places.
    fn scout(seen: usize, sites: usize, men: &[&str], switches: &[&str]) -> Vec<(String, Cell)> {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=E1\n2=ENGINEER\n3=ADOG\n[BuildingTypes]\n1=GACNST\n2=GAPILE\n3=GAYARD\n\
             [E1]\nStrength=125\nSpeed=4\n[ADOG]\nStrength=100\nSpeed=8\n\
             [ENGINEER]\nStrength=75\nSpeed=9\nEngineer=yes\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
             [GAPILE]\nStrength=500\nFactory=InfantryType\n\
             [GAYARD]\nStrength=1000\nNaval=yes\nFactory=UnitType\n",
        );
        let units: Vec<_> = (men.iter().zip(0..))
            .map(|(code, i)| {
                serde_json::json!({"id":code,"type":code,"category":"infantry",
                    "x":6,"y":8 + i,"health":100,"capabilities":["march"]})
            })
            .collect();
        let row = "0".repeat(14) + &"2".repeat(30);
        let rows: Vec<_> = (0..40)
            .map(|y| serde_json::json!({"x":0,"y":y,"cells":&row[..seen]}))
            .collect();
        let keys: Vec<usize> = (0..sites).map(|i| 5 * 512 + 18 + i).collect();
        let v = serde_json::json!({"tick":200,"frame":3_200,"rally":[5,5],"units":units,
            "actions":[],"terrain":[],"neutralBuildings":[],"production":[],"enemies":[],
            "map":{"width":64,"height":64},"placeable":[{"type":"GAYARD","category":"building","keys":keys}],
            "buildings":[
                {"id":"h","type":"GACNST","category":"building","x":5,"y":5,"health":100},
                {"id":"b","type":"GAPILE","category":"building","x":2,"y":5,"health":100}],
            "exploredTerrain":rows});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = crate::campaign::Opening::Island;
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
        Strand::default().plan(&t, &mut Activity::default(), &mut out);
        out.iter()
            .filter_map(|(_, o)| match o {
                Intent::Route(u, to, _) => Some((u.code.to_owned(), *to)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_fastest_soldier_uncovers_the_shore() {
        let men = ["E1", "ADOG", "ENGINEER"];
        let sent = scout(13, 0, &men, &[]);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0].0, "ADOG", "an engineer has other work");
        assert!((9..13).contains(&sent[0].1.0), "{sent:?}");
        assert!(scout(13, 0, &["ENGINEER"], &[]).is_empty());
        assert!(scout(13, 0, &men, &["--ablate", "shore-walk"]).is_empty());
    }

    #[test]
    fn nobody_walks_where_a_yard_has_a_place() {
        assert!(scout(13, 3, &["ADOG"], &[]).is_empty());
    }
}
