//! Living bombs against a crowd. A terrorist kills everybody within a cell
//! and a half for the price of two riflemen, a demolition truck clears five
//! cells. Both are worthless against a lone soldier and deadly to their own
//! guard, so they wait behind it until the blast pays.
use super::*;
use crate::{rules::Stats, strategic::point};
use buro_search::Blast;

/// Above the squads and the guard's line, below a repair in progress.
const PRIORITY: u8 = 217;
/// A bomb that runs farther is shot on the way.
const RUN: i32 = 14;
/// Cells behind the foremost gun where the bombs wait.
const BEHIND: i32 = 6;

struct Body {
    at: Cell,
    hp: i32,
    value: i64,
    blast: Blast,
    own: bool,
}

/// What the blast at `p` destroys, in credits: the rival's loss less the own.
fn yield_at(p: Cell, bodies: &[Body]) -> i64 {
    bodies
        .iter()
        .map(|b| {
            let far = point(p).distance(point(b.at));
            let done = i64::from(b.blast.at(far).min(b.hp).max(0));
            // A wounded soldier shoots like a healthy one.
            let part = if done >= i64::from(b.hp) {
                100
            } else {
                done * 40 / i64::from(b.hp.max(1))
            };
            b.value * part / 100 * if b.own { -1 } else { 1 }
        })
        .sum()
}

fn carries_a_bomb(s: &Stats) -> bool {
    s.primary.suicide && s.explodes && s.death.base > 0 && s.death.radius >= SCALE && !s.air
}

impl Commander {
    pub fn charge<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("bomb-charge") {
            return;
        }
        let bombs = t
            .ids
            .units
            .iter()
            .map(|(&id, &u)| (id, u, t.book.profile(u)))
            .filter(|(_, _, s)| carries_a_bomb(s))
            .collect::<Vec<_>>();
        if bombs.is_empty() {
            return;
        }
        let worth = |s: &Stats| i64::from(s.price.max(0));
        // Two bombs on the same spot waste one of them.
        let mut taken: Vec<Cell> = Vec::new();
        for (id, u, s) in bombs {
            let foes = t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && !e.stats.air && !e.stats.building)
                .filter(|e| e.center().d(u.pos) <= (RUN + 4).pow(2))
                .take(96)
                .collect::<Vec<_>>();
            let bodies = foes
                .iter()
                .map(|e| Body {
                    at: e.center(),
                    hp: e.stats.hp(e.object),
                    value: worth(&e.stats),
                    blast: s.blast(&e.stats),
                    own: false,
                })
                .chain(
                    t.w.units
                        .iter()
                        .filter(|o| o.id != u.id && o.pos.d(u.pos) <= (RUN + 4).pow(2))
                        .map(|o| {
                            let p = t.book.profile(*o);
                            Body {
                                at: o.pos,
                                hp: p.hp(*o),
                                value: worth(&p),
                                blast: s.blast(&p),
                                own: true,
                            }
                        }),
                )
                .collect::<Vec<_>>();
            let radius = (s.death.radius / SCALE).max(1);
            let best = foes
                .iter()
                .filter(|e| e.center().d(u.pos) <= RUN * RUN)
                .filter(|e| taken.iter().all(|q| q.d(e.center()) > radius * radius))
                .map(|e| (yield_at(e.center(), &bodies), *e))
                .max_by_key(|(v, e)| (*v, Reverse(e.center().d(u.pos)), e.object.id));
            if let Some((gain, e)) = best
                && gain >= worth(&s) * 3 / 2
            {
                taken.push(e.center());
                a.occupied.insert(id);
                a.events.push("bomb_charge");
                let offer =
                    t.w.actions(u)
                        .find(|x| x["kind"] == "attack" && text(x, "target") == e.object.id);
                if text(u.raw, "target") != e.object.id {
                    out.push((
                        PRIORITY,
                        match offer {
                            Some(x) => Intent::Offered(x),
                            None => Intent::Route(u, e.center(), false),
                        },
                    ));
                }
                continue;
            }
            let Some(def) = t.intel.directive.operation.rush_defense else {
                continue;
            };
            // Out of the guard's line until then.
            let len = def.anchor.d(def.toward).isqrt().max(1);
            let post = Cell(
                def.anchor.0 - (def.toward.0 - def.anchor.0) * BEHIND / len,
                def.anchor.1 - (def.toward.1 - def.anchor.1) * BEHIND / len,
            );
            a.occupied.insert(id);
            if u.pos.d(post) > 5 * 5 && t.map.walk(post) {
                out.push((PRIORITY, Intent::Route(u, post, false)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLAST: Blast = Blast {
        damage: 225,
        radius: 512,
        edge: 50,
    };

    fn body(x: i32, own: bool) -> Body {
        Body {
            at: Cell(x, 10),
            hp: 125,
            value: 100,
            blast: BLAST,
            own,
        }
    }

    #[test]
    fn a_crowd_pays_and_a_lone_soldier_does_not() {
        let crowd = [
            body(10, false),
            body(10, false),
            body(11, false),
            body(9, false),
        ];
        assert_eq!(yield_at(Cell(10, 10), &crowd), 400);
        assert_eq!(yield_at(Cell(10, 10), &crowd[..1]), 100);
        assert_eq!(yield_at(Cell(30, 10), &crowd), 0, "out of reach");
    }

    #[test]
    fn the_own_guard_in_the_blast_counts_against_it() {
        let mixed = [
            body(10, false),
            body(10, false),
            body(11, true),
            body(9, true),
        ];
        assert_eq!(yield_at(Cell(10, 10), &mixed), 0);
    }
}
