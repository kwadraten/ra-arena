//! Drives harvesters through a crowd of soldiers that fights at the base. A
//! harvester has a thousand hit points that rifles hardly scratch, and every
//! soldier under its treads is gone. While the crowd shoots at it, nobody
//! shoots at the guard. One harvester costs as much as fourteen soldiers, so
//! this pays against a dense crowd in an open fight only.
use super::*;

/// Fewer soldiers are left to the guard.
const CROWD: usize = 10;
/// Farther away the fight is over before the harvester arrives.
const DRIVE: i32 = 16;
/// Above every economic and tactical order for a harvester.
const PRIORITY: u8 = 218;
/// A pass ends here even if something blocks the way.
const PASS: u32 = 240;

/// Soldiers within a harvester's width of the way from `from` to `to`.
fn swath(from: Cell, to: Cell, crowd: &[Cell]) -> usize {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = dx * dx + dy * dy;
    if len == 0 {
        return 0;
    }
    crowd
        .iter()
        .filter(|p| {
            let (x, y) = (p.0 - from.0, p.1 - from.1);
            let along = x * dx + y * dy;
            let side = (x * dy - y * dx).abs();
            // Half a cell and a bit to each side of the line.
            (0..=len).contains(&along) && i64::from(side).pow(2) * 9 <= i64::from(len) * 5
        })
        .count()
}

/// The end of the best pass: most soldiers for the way, a little beyond the
/// last one.
fn course(from: Cell, crowd: &[Cell], free: &dyn Fn(Cell) -> bool) -> Option<(Cell, usize)> {
    crowd
        .iter()
        .filter(|p| p.d(from) > 0)
        .filter_map(|p| {
            let n = p.d(from).isqrt().max(1);
            let end = Cell(p.0 + (p.0 - from.0) * 2 / n, p.1 + (p.1 - from.1) * 2 / n);
            let end = if free(end) { end } else { *p };
            let hit = swath(from, end, crowd);
            (free(end) && hit >= 3).then_some((hit * 100 / (n as usize + 5), hit, end))
        })
        .max()
        .map(|(_, hit, end)| (end, hit))
}

/// Whether the fight is open. A guard that wins anyway keeps its income, and
/// a wreck helps nobody.
fn worthwhile(own: i64, foe: i64, hp: i32, begun: bool) -> bool {
    foe > 0 && own * 2 < foe * 3 && hp >= if begun { 20 } else { 55 }
}

/// Trail a committed ground unit, never a scout or the objective itself.
/// This grants no extra power towards authorising an attack.
fn trail(t: &Turn, a: &Activity, u: Object) -> Option<Cell> {
    let p = a
        .assignments
        .iter()
        .filter_map(|(&id, job)| {
            if job.gather || !matches!(job.role, Role::Advance | Role::Intercept) {
                return None;
            }
            let v = t.ids.get(id)?;
            let d = v.pos.d(u.pos);
            (d > 25
                && !t.book.profile(v).air
                && !t.book.profile(v).naval
                && v.pos.d(job.goal) < u.pos.d(job.goal)
                && !t.intel.knowledge.avoid(u.pos, v.pos)
                && t.intel.targets.iter().any(|e| {
                    e.enemy
                        && e.object.category == "infantry"
                        && e.center().d(v.pos).min(e.center().d(job.goal)) <= DRIVE * DRIVE
                }))
            .then_some((d, v.pos))
        })
        .min()?
        .1;
    (!crate::investment::miner_risk_at(t, u, p)).then_some(p)
}

/// The only reliable evidence that a mine worker is free is current
/// command authority. An ordinary hauler must also have known empty cargo.
pub(crate) fn available(t: &Turn, a: &Activity, id: Actor, u: Object, crew: bool) -> bool {
    (crew || t.book.has_role(u.code, UnitRole::Miner))
        && u.can("march")
        && !a.occupied.contains(&id)
        && !a.breaking.contains(&id)
        && !t.ids.unloading.contains(u.id)
        && !matches!(text(u.raw, "mission"), "Enter" | "Unload")
        && u.hp.unwrap_or(0) >= t.policy.knobs.get(crate::params::P::CrushMinHp)
        && match num(u.raw, "cargo") {
            Some(n) => n == 0,
            None => crew || t.book.mine_crew(u.code).is_some(),
        }
}

fn support<'a>(t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
    let worker = t
        .book
        .mines
        .host
        .as_deref()
        .and_then(|code| t.book.mine_crew(code))
        .map(|c| c.0);
    let close = t.policy.knobs.get(crate::params::P::CrushReachCells);
    for (&id, &u) in &t.ids.units {
        let crew = Some(u.code) == worker;
        if !available(t, a, id, u, crew) {
            continue;
        }
        let s = t.book.profile(u);
        let mut best = None;
        for &e in &t.intel.targets {
            let p = e.center();
            let d = u.pos.d(p);
            let drone = e.object.category == "vehicle"
                && (e.object.code == knowledge::DRONE_CODE || e.stats.can_parasite(&s));
            if !e.enemy
                || !t.w.enemy(e.object.id)
                || d > close * close
                || e.stats.air
                || e.stats.explodes
                || !(e.object.category == "infantry" || drone)
            {
                continue;
            }
            let h = s.hit(&e.stats);
            let shot = (h.damage > 0)
                .then(|| crate::tower::direct(t.w, u, e))
                .flatten();
            let in_range =
                shot.is_some() && (h.min..=h.range).contains(&point(u.pos).distance(point(p)));
            // No chasing drones. A gunless miner needs a legal crossing,
            // including protection from undeclared deployment states.
            if !in_range && (drone || t.intel.knowledge.avoid(u.pos, p)) {
                continue;
            }
            let order = if let Some(fire) = shot {
                (
                    Intent::Offered(fire),
                    if crew {
                        "freed_crew_attack"
                    } else {
                        "miner_fire"
                    },
                )
            } else if !crew
                && s.definitely_crushes(&e.stats)
                && u.can("move_target")
                && d > 0
                && t.map.can_cross(u.pos, p)
            {
                (Intent::Interact(u, "move_target", e.object), "trample")
            } else {
                continue;
            };
            let key = (
                in_range,
                drone,
                e.stats.engineer || e.stats.spy,
                e.stats.deploys_radiation(),
                Reverse(d),
                e.priority(),
                Reverse(p),
            );
            if best.as_ref().is_none_or(|(k, _, _)| key > *k) {
                best = Some((key, order, (!in_range).then_some(p)));
            }
        }
        let (order, event) = match best {
            Some((_, order, None)) => order,
            _ if crate::investment::miner_risk_at(t, u, u.pos) => continue,
            Some((_, order, Some(p))) if !crate::investment::miner_risk_at(t, u, p) => order,
            None if !crew => {
                let Some(p) = trail(t, a, u) else {
                    continue;
                };
                (Intent::Route(u, p, false), "miner_support")
            }
            _ => continue,
        };
        a.occupied.insert(id);
        a.events.push(event);
        out.push((PRIORITY, order));
    }
}

impl Commander {
    pub fn trample<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("harvester-crush") {
            return;
        }
        if t.map.atlas.oil_only {
            self.passes.clear();
            support(t, a, out);
            return;
        }
        let drivers =
            t.w.units
                .iter()
                .filter(|u| {
                    let s = t.book.profile(**u);
                    t.book.has_role(u.code, crate::rules::Role::Miner) && s.crusher() && s.speed > 0
                })
                .map(|u| (t.ids.id(*u), *u))
                .collect::<Vec<_>>();
        let near_home = |p: Cell| {
            t.w.bases
                .iter()
                .any(|b| !crate::economy::TECH.contains(&b.code) && b.pos.d(p) <= 12 * 12)
        };
        let foes = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy && e.danger > 0 && e.object.category == "infantry" && near_home(e.center())
            })
            .take(128)
            .collect::<Vec<_>>();
        if foes.len() < CROWD || drivers.is_empty() {
            self.passes.clear();
            return;
        }
        let guard =
            t.w.units
                .iter()
                .filter(|u| u.category == "infantry")
                .filter(|u| foes.iter().any(|e| e.center().d(u.pos) <= 12 * 12))
                .collect::<Vec<_>>();
        let sample = foes[0].stats;
        let guns = t.w.bases.iter().filter(|b| {
            let s = t.book.profile(**b);
            s.primary.base > 0 && foes.iter().any(|e| e.center().d(b.pos) <= 9 * 9)
        });
        let own = guard
            .iter()
            .map(|u| mass::power(t.book.profile(**u), u.hp.unwrap_or(100), &sample))
            .chain(guns.map(|b| mass::power(t.book.profile(*b), b.hp.unwrap_or(100), &sample)))
            .sum::<i64>();
        let body = t.book.get("E2", "infantry", 0, None);
        let foe = foes
            .iter()
            .map(|e| mass::power(e.stats, e.object.hp.unwrap_or(100), &body))
            .sum::<i64>();
        // Shots are exchanged already, so the crowd stands still.
        let engaged = foes.iter().any(|e| {
            let c = e.center();
            guard.iter().any(|u| u.pos.d(c) <= 25)
                || t.w
                    .bases
                    .iter()
                    .any(|b| t.book.profile(*b).primary.base > 0 && b.pos.d(c) <= 36)
        });
        for (id, u) in drivers {
            let s = t.book.profile(u);
            if a.breaking.contains(&id) {
                self.passes.remove(&id);
                continue;
            }
            let begun = self.passes.contains_key(&id);
            if !engaged && !begun || !worthwhile(own, foe, u.hp.unwrap_or(100), begun) {
                self.passes.remove(&id);
                continue;
            }
            let crowd = foes
                .iter()
                .filter(|e| s.definitely_crushes(&e.stats))
                .map(|e| e.center())
                .filter(|p| p.d(u.pos) <= DRIVE * DRIVE)
                .collect::<Vec<_>>();
            let kept = self.passes.get(&id).copied().filter(|(goal, since)| {
                goal.d(u.pos) > 4
                    && t.w.frame.saturating_sub(*since) < PASS
                    && swath(u.pos, *goal, &crowd) >= 2
            });
            let free = |p: Cell| t.map.walk(p) && !t.map.obstruction(p);
            let Some((goal, since)) =
                kept.or_else(|| course(u.pos, &crowd, &free).map(|(p, _)| (p, t.w.frame)))
            else {
                self.passes.remove(&id);
                continue;
            };
            self.passes.insert(id, (goal, since));
            a.occupied.insert(id);
            a.events.push("trample");
            out.push((PRIORITY, Intent::Route(u, goal, false)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pass_goes_through_the_thick_of_the_crowd() {
        let from = Cell(10, 10);
        let mut crowd = (14..20).map(|x| Cell(x, 10)).collect::<Vec<_>>();
        crowd.extend([Cell(10, 14), Cell(10, 15)]);
        let (end, hit) = course(from, &crowd, &|_| true).unwrap();
        assert_eq!((end.1, hit), (10, 6));
        assert!(end.0 >= 19, "nobody is left out");
        // Nobody is worth a drive into a wall.
        assert_eq!(course(from, &crowd, &|_| false), None);
        // Scattered soldiers never stand in one line.
        let loose = [Cell(14, 10), Cell(10, 14), Cell(6, 10)];
        assert_eq!(course(from, &loose, &|_| true), None);
        assert_eq!(swath(from, from, &crowd), 0);
    }

    #[test]
    fn a_won_or_hopeless_drive_is_not_started() {
        assert!(worthwhile(100, 100, 100, false));
        assert!(!worthwhile(151, 100, 100, false), "the guard wins alone");
        assert!(!worthwhile(100, 0, 100, false));
        assert!(!worthwhile(100, 100, 50, false));
        // Once inside, it goes on until it is nearly a wreck.
        assert!(worthwhile(100, 100, 50, true));
        assert!(!worthwhile(100, 100, 15, true));
    }
}
