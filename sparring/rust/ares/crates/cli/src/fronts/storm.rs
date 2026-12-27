//! One body, one target. Forty soldiers break a pillbox in one second and a
//! construction yard in six, but only if all of them shoot at it. In a storm
//! the soldiers with an armed enemy in range share these enemies by expected
//! damage, and everybody else goes for the same prey until it is gone.
use super::{
    firing::{choose, volley},
    *,
};
use std::collections::BTreeSet;

/// Only a retreat to the repair bay or an evasive jump comes first.
const PRIORITY: u8 = 214;

#[derive(Default)]
pub(super) struct Storm {
    body: BTreeSet<Actor>,
    goal: Option<Cell>,
    prey: Option<String>,
}

struct Mark<'a> {
    id: &'a str,
    at: Cell,
    size: (i32, i32),
    hp: i32,
    due: i32,
    stats: Stats,
    armed: bool,
    prize: i32,
}

/// Squared distance to the nearest cell of a footprint.
fn gap(from: Cell, at: Cell, size: (i32, i32)) -> i32 {
    Cell(
        from.0.clamp(at.0, at.0 + size.0.max(1) - 1),
        from.1.clamp(at.1, at.1 + size.1.max(1) - 1),
    )
    .d(from)
}

/// Lower is better: the way there, the volleys it takes, less what it is worth.
/// An armed enemy that reaches the body comes before every quiet building.
fn appeal(way: i32, volleys: i32, prize: i32, armed: bool, held: bool) -> i32 {
    way * 12 + volleys.min(60) * 4
        - prize
        - i32::from(armed && way <= 9) * 400
        - i32::from(held) * 90
}

impl Commander {
    /// Hands a body over to the storm for this decision.
    pub(super) fn assault(&mut self, a: &mut Activity, body: &[Member], goal: Cell) {
        self.storm.goal = Some(goal);
        for m in body {
            self.storm.body.insert(m.id);
            a.occupied.insert(m.id);
        }
    }

    pub fn storm<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        let body = std::mem::take(&mut self.storm.body);
        let Some(goal) = self.storm.goal.take().filter(|_| !body.is_empty()) else {
            self.storm.prey = None;
            return;
        };
        let units = body
            .iter()
            .filter_map(|&id| t.ids.get(id))
            .map(|u| (u, t.book.profile(u)))
            .collect::<Vec<_>>();
        if units.is_empty() {
            return;
        }
        let mut order = units.iter().map(|x| x.0.pos).collect::<Vec<_>>();
        order.sort_unstable_by_key(|p| (p.d(goal), *p));
        let heart = order[order.len() / 2];
        let mut marks = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && !e.stats.air && !e.stats.naval)
            .filter(|e| e.stats.building || e.danger > 0 || e.miner)
            .filter(|e| e.center().d(heart) <= 22 * 22)
            .take(128)
            .map(|e| Mark {
                id: e.object.id,
                at: e.object.pos,
                size: if e.stats.building {
                    e.stats.footprint
                } else {
                    (1, 1)
                },
                hp: e.stats.full.max(1) * e.object.hp.unwrap_or(100).clamp(1, 100) / 100,
                due: 0,
                stats: e.stats,
                armed: e.danger > 0,
                prize: match t.book.kind(e.object.code) {
                    Kind::ConYard => 260,
                    Kind::Barracks | Kind::Factory => 200,
                    Kind::Refinery => 80,
                    Kind::Power => 60,
                    _ => 0,
                },
            })
            .collect::<Vec<_>>();
        let sample = units[0].1;
        let held = self.storm.prey.take();
        let prey = marks
            .iter()
            .enumerate()
            .filter(|(_, m)| volley(sample, &m.stats) > 0)
            .min_by_key(|(i, m)| {
                let strength = volley(sample, &m.stats) * units.len() as i32;
                (
                    appeal(
                        gap(heart, m.at, m.size).isqrt(),
                        m.hp / strength.max(1),
                        m.prize,
                        m.armed,
                        held.as_deref() == Some(m.id),
                    ),
                    *i,
                )
            })
            .map(|x| x.0);
        self.storm.prey = prey.map(|i| marks[i].id.to_owned());
        let mut free = Vec::new();
        for (u, s) in units {
            if s.primary.base <= 0 {
                continue;
            }
            let reach = (s.primary.range / SCALE).max(1);
            let aim = text(u.raw, "target");
            // A soldier who is shooting at somebody dangerous goes on.
            if let Some(m) = marks
                .iter_mut()
                .find(|m| m.armed && m.id == aim && gap(u.pos, m.at, m.size) <= reach * reach)
            {
                m.due += volley(s, &m.stats);
                continue;
            }
            free.push((u, s, reach, aim));
        }
        for (u, s, reach, aim) in free {
            let near = marks
                .iter()
                .enumerate()
                .filter(|(_, m)| m.armed && gap(u.pos, m.at, m.size) <= reach * reach)
                .filter(|(_, m)| volley(s, &m.stats) > 0)
                .map(|(i, m)| (i, m.hp, m.hp - m.due, gap(u.pos, m.at, m.size)))
                .collect::<Vec<_>>();
            let Some(i) = choose(&near).or(prey) else {
                out.push((PRIORITY, Intent::Route(u, goal, true)));
                continue;
            };
            marks[i].due += volley(s, &marks[i].stats);
            let busy = if t.policy.knobs.on("dropped-attack") {
                u.pursues(marks[i].id)
            } else {
                marks[i].id == aim
            };
            if busy {
                continue;
            }
            let offer =
                t.w.actions(u)
                    .find(|x| x["kind"] == "attack" && text(x, "target") == marks[i].id);
            out.push((
                PRIORITY,
                match offer {
                    Some(x) => Intent::Offered(x),
                    None => Intent::Route(u, marks[i].at, true),
                },
            ));
        }
        a.events.push("storm");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guns_in_reach_come_first_and_then_the_yard() {
        // (way, volleys, prize, armed, held)
        let gun = appeal(6, 1, 0, true, false);
        let yard = appeal(8, 6, 260, false, false);
        let plant = appeal(3, 2, 60, false, false);
        assert!(gun < yard && yard < plant);
        // A gun at the far end of the base does not pull the body away.
        assert!(appeal(16, 1, 0, true, false) > yard);
        // Equal targets do not alternate.
        assert!(appeal(5, 2, 0, false, true) < appeal(4, 2, 0, false, false));
    }

    /// The orders of one tank at (10, 10) in a storm on a barracks nine cells
    /// away, which it holds as its target in this state.
    fn orders(mission: &str, in_range: bool, target: &str, ablate: bool) -> Vec<String> {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=APOC\n[BuildingTypes]\n1=NAHAND\n[APOC]\nStrength=800\nCost=1750\n\
             Speed=4\nPrimary=Gun\n[NAHAND]\nStrength=500\nCost=500\nFactory=InfantryType\n\
             [Gun]\nDamage=100\nROF=80\nRange=5\nWarhead=W\n\
             [W]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n",
        );
        let v = serde_json::json!({"tick":1,"frame":16,"rally":[5,5],"buildings":[],"terrain":[],
            "units":[{"id":"u","type":"APOC","category":"vehicle","x":10,"y":10,"health":40,
                "mission":mission,"targetInRange":in_range,"target":target,
                "capabilities":["march","attack_march"]}],
            "neutralBuildings":[],"production":[],"exploredTerrain":[],
            "actions":[{"id":"hit","kind":"attack","unit":"u","target":"e"}],
            "enemies":[{"id":"e","type":"NAHAND","category":"building","x":19,"y":10,"health":60}]});
        let w = crate::world::World::read(&v).unwrap();
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut args = vec![];
        if ablate {
            args = ["--ablate", "dropped-attack"].map(Into::into).to_vec();
        }
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &crate::strategic::Intel::read(&w, &book, Default::default()),
            map: &crate::geography::Geography::default(),
            book: &book,
            policy: crate::options::Options::parse(args).unwrap().policy,
        };
        let mut c = Commander::default();
        c.storm.goal = Some(Cell(19, 10));
        c.storm.body.insert(ids.id(w.units[0]));
        let mut out = vec![];
        c.storm(&t, &mut Activity::default(), &mut out);
        crate::execute::resolve(&w, out)
    }

    #[test]
    fn a_tank_that_only_remembers_its_target_is_sent_again() {
        assert_eq!(orders("Guard", false, "e", false), ["hit"]);
        assert!(orders("Attack", false, "e", false).is_empty(), "on its way");
        assert!(orders("Guard", true, "e", false).is_empty(), "it fires");
        assert_eq!(orders("Guard", false, "", false), ["hit"]);
        assert!(orders("Guard", false, "e", true).is_empty(), "switched off");
    }

    #[test]
    fn a_wide_building_is_near_at_its_edge() {
        assert_eq!(gap(Cell(9, 11), Cell(10, 10), (4, 4)), 1);
        assert_eq!(gap(Cell(20, 13), Cell(10, 10), (4, 4)), 49);
        assert_eq!(gap(Cell(11, 11), Cell(10, 10), (4, 4)), 0);
    }
}
