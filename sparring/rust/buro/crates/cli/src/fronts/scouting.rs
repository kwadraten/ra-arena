use super::*;
#[cfg(test)]
mod availability;
mod recruit;
mod watch;

/// Scouts from this score on are twice as fast as riflemen.
const QUICK: i32 = 600;
const REVISIT: u32 = 1_101;

pub(super) fn score(t: &Turn, code: &str, category: &str) -> Option<i32> {
    let s = t.book.get(code, category, 0, None);
    if s.engineer
        || s.spy
        || s.naval
        || s.explodes
        || s.demolition
        || s.primary.suicide
        || s.secondary.suicide
        || s.speed <= 0
        || !s.cost_known
        || t.book.has_role(code, UnitRole::Miner)
        || s.building
        || s.armor >= 5
        || !Member::scout_role(code, s)
    {
        return None;
    }
    // Speed must dominate: any speed point outweighs every possible sight
    // difference, while sight only breaks ties between equally fast units.
    s.sight.clamp(0, 14).checked_add(s.speed.checked_mul(100)?)
}

fn rushing(t: &Turn) -> bool {
    crate::campaign::rushing(t)
}

/// A few likely seats are left to two scouts. Otherwise the search takes as
/// long as walking the border does, which more scouts share.
fn hunted(atlas: &crate::atlas::Atlas) -> bool {
    let best = atlas.leads.iter().map(|x| x.1).max().unwrap_or(0);
    best > 0 && best * 4 < buro_strategy::seat::UNIT
}

/// The lead that settles the most probability per step.
fn lead(
    leads: &[(Cell, u64)],
    from: Cell,
    old: Option<Cell>,
    free: impl Fn(Cell) -> bool,
) -> Option<Cell> {
    // Turning around for each new estimate would waste the walk.
    if let Some(p) = old.filter(|p| leads.iter().any(|x| x.0 == *p) && free(*p)) {
        return Some(p);
    }
    leads
        .iter()
        .filter(|x| free(x.0))
        .max_by_key(|(p, mass)| (mass * 64 / (from.d(*p).isqrt() as u64 + 20), Reverse(*p)))
        .map(|x| x.0)
}

/// The rival's seat is still a guess.
pub(crate) fn hunting(t: &Turn) -> bool {
    t.map.atlas.unsettled && t.policy.knobs.on("seat-belief")
}

fn demand(t: &Turn) -> usize {
    if !t.policy.knobs.on("scouting") || !t.policy.knobs.on("pickets") {
        return 0;
    }
    let g = t.map;
    let n = g.atlas.opposite.is_some_and(|p| !g.visible(p));
    let mut candidates = g
        .atlas
        .fields
        .iter()
        .filter(|f| f.pos.d(t.w.home) > 256 && g.unscouted(f.pos, t.w.frame, REVISIT));
    let unvisited = candidates.by_ref().take(4).count();
    if rushing(t) && (n || t.intel.directive.scout.is_some() || unvisited > 0) {
        return t
            .policy
            .knobs
            .get(crate::params::P::FrontsRushScouts)
            .clamp(1, 4) as usize;
    }
    // Preparations take over a thousand frames, which only an early look at
    // the rival buys. A second scout covers the other likely seats.
    if hunting(t) {
        return match (t.w.frame, hunted(&g.atlas)) {
            (6000.., _) => 1,
            // The first two should have reached the likeliest seat by now.
            (1_400.., _) | (_, true) => 4,
            _ => 2,
        };
    }
    if unvisited >= 3 && g.atlas.opposite.is_some_and(|p| p.d(t.w.home) > 2600) {
        2
    } else {
        usize::from(n || t.intel.directive.scout.is_some() || unvisited > 0)
    }
}

fn rank(t: &Turn, u: Object) -> Option<i32> {
    if u.hp.is_some_and(|hp| hp <= 30) {
        return None;
    }
    score(t, u.code, u.category)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScoutBid {
    Ordinary,
    Vacancy,
    Advance,
}

pub(crate) struct Recruitment {
    pub bid: (u8, String),
    pub kind: ScoutBid,
}

pub(crate) fn request(
    t: &Turn,
    a: &Activity,
    production: &crate::production::Production,
    danger: bool,
) -> Option<Recruitment> {
    let w = t.w;
    let required = demand(t);
    let rush = rushing(t);
    let hunt = hunting(t);
    if w.cash.unwrap_or(0) < 600
        || (!rush
            && !hunt
            && w.frame > 2400
            && (t.intel.directive.local_pressure > 900 || w.cash.unwrap_or(0) < 1600))
    {
        return None;
    }
    if required == 0 {
        return recruit::spare(t, a, production, danger, true).map(|bid| Recruitment {
            bid,
            kind: ScoutBid::Vacancy,
        });
    }
    // Riflemen could scout as well, but they need twice the time.
    let slow = |s: i32| hunt && s < QUICK;
    let current = w
        .units
        .iter()
        .filter(|u| score(t, u.code, u.category).is_some_and(|s| !slow(s)))
        .count();
    let spares = usize::from(
        w.count_codes(t.book.codes_of_kind(Kind::Factory)) > 0
            && t.policy.knobs.on("security")
            && w.frame > 1400,
    );
    // The nominal count already includes any retained sentries. If the
    // opening quota is filled, check for one actual departure, without
    // subtracting the insurance post again or pooling its owner twice.
    if current >= required + spares {
        return recruit::spare(t, a, production, danger, false).map(|bid| Recruitment {
            bid,
            kind: ScoutBid::Vacancy,
        });
    }
    if list(w.view, "production")
        .iter()
        .any(|q| score(t, text(q, "type"), text(q, "category")).is_some_and(|s| !slow(s)))
    {
        return None;
    }
    w.offers
        .iter()
        .take(256)
        .filter(|x| x["kind"] == "produce")
        .filter_map(|order| {
            let code = text(order, "type");
            let cat = text(order, "category");
            let rank = score(t, code, cat)?;
            let s = t.book.get(code, cat, 0, None);
            if s.price > w.cash.unwrap_or(0) || slow(rank) {
                return None;
            }
            Some((rank, code))
        })
        .max_by_key(|(rank, code)| (*rank, std::cmp::Reverse(*code)))
        .filter(|(_, code)| !production.requested(code))
        .map(|(_, code)| {
            (
                // Above the soldiers of the opening, which share the queue.
                if hunt {
                    238
                } else if current == 0 {
                    236
                } else {
                    217
                },
                code.to_owned(),
            )
        })
        .map(|bid| {
            if !danger && recruit::leads(t, a, production, &bid.1) {
                Recruitment {
                    bid: (249, bid.1),
                    kind: ScoutBid::Advance,
                }
            } else {
                Recruitment {
                    bid,
                    kind: ScoutBid::Ordinary,
                }
            }
        })
}
impl Commander {
    pub(super) fn scout(&self, t: &Turn, members: &[Member], a: &mut Activity) {
        let mut n = demand(t);
        let mut entries = Vec::new();
        if t.policy.knobs.on("scouting")
            && t.policy.knobs.on("pickets")
            && t.policy.knobs.on("lanes")
        {
            for (i, l) in self.network.lanes.iter().enumerate() {
                if let Some(p) = l.entry
                    && t.map.surveyable(p)
                    && t.map.unscouted(p, t.w.frame, 640)
                    && !self.retry.contains_key(&p)
                    && !t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
                {
                    entries.push((t.map.age(p, t.w.frame), i, p));
                }
            }
            // Reuse available scouts before asking production for more.
            let spare = members.iter().filter(|m| m.core()).count() / 6;
            n = n.max(entries.len().min(1 + spare));
        }
        // A second question can employ a spare observer but cannot claim
        // a defender or enlarge the heavy column.
        let current = n;
        let probes = &t.intel.knowledge.probes;
        if !probes.is_empty()
            && !hunting(t)
            && t.policy.knobs.on("scouting")
            && t.policy.knobs.on("pickets")
            && t.intel.directive.local_pressure == 0
        {
            n = n.max(probes.len().min(2));
        }
        if n == 0 {
            return;
        }
        let mut options = members
            .iter()
            .filter_map(|m| {
                let u = m.u;
                if a.assignments.contains_key(&m.id) {
                    return None;
                }
                let score = rank(t, u)?;
                let already = self
                    .routes
                    .get(&m.id)
                    .is_some_and(|p| p.mission.role == Role::Scout);
                Some((
                    Reverse(score + i32::from(already) * 800),
                    m.id,
                    u.pos,
                    m.s.sight,
                    m.s.air || m.s.aircraft,
                    m.core(),
                ))
            })
            .collect::<Vec<_>>();
        options.sort_unstable();
        let hunt = hunting(t);
        // `already` adds 800 points, so ask the rules for the plain speed.
        let quick = |id: buro_tasks::Actor| {
            members
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| score(t, m.u.code, m.u.category))
                .is_some_and(|s| s >= QUICK)
        };
        if hunt && options.iter().any(|o| quick(o.1)) {
            options.retain(|o| quick(o.1));
        }
        let mut selected: Vec<Cell> = Vec::new();
        let g = t.map;
        for (_, id, from, sight, air, core) in options {
            let extra = selected.len() >= current;
            if extra && (core || !quick(id)) {
                continue;
            }
            let mut goals = self.surveys.clone();
            goals.extend(t.intel.directive.scout);
            goals.extend(a.outlook.frontier);
            goals.extend(g.atlas.opposite);
            let seats: &[Cell] = if g.atlas.unsettled {
                &g.atlas.starts
            } else {
                &[]
            };
            goals.extend(seats.iter().copied().filter(|p| p.d(t.w.home) > 256));
            let old = self
                .routes
                .get(&id)
                .filter(|p| p.mission.role == Role::Scout)
                .map(|p| p.mission.goal);
            goals.extend(old);
            let lanes = self.network.lanes.len().max(1);
            let preferred = if let Some(prev) = self
                .routes
                .get(&id)
                .filter(|p| p.mission.role == Role::Scout)
            {
                prev.mission.lane % lanes
            } else {
                self.scout_lane.get() % lanes
            };
            let lane_waypoint = self
                .network
                .lanes
                .get(preferred)
                .filter(|l| l.cells.len() > 4)
                .and_then(|l| {
                    l.cells
                        .iter()
                        .copied()
                        .find(|&p| {
                            g.surveyable(p)
                                && p.d(t.w.home) > 14 * 14
                                && !g.visible(p)
                                && g.unscouted(p, t.w.frame, 640)
                                && !self.retry.contains_key(&p)
                                && !t.intel.knowledge.avoid(from, p)
                                && selected.iter().all(|q| q.d(p) >= 16)
                        })
                        .or_else(|| {
                            l.entry.filter(|&p| {
                                g.surveyable(p)
                                    && g.unscouted(p, t.w.frame, 640)
                                    && !self.retry.contains_key(&p)
                                    && !t.intel.knowledge.avoid(from, p)
                                    && selected.iter().all(|q| q.d(p) >= 16)
                            })
                        })
                });
            let entrance = entries
                .iter()
                .filter(|(_, _, p)| {
                    selected.iter().all(|q| q.d(*p) >= 16) && !t.intel.knowledge.avoid(from, *p)
                })
                .max_by_key(|(age, i, p)| {
                    (
                        i32::from(preferred == *i % lanes),
                        Some(*p) == old,
                        age.unwrap_or(u32::MAX),
                        Reverse(from.d(*p)),
                        Reverse(*i),
                    )
                });
            let best = goals
                .into_iter()
                .filter(|q| {
                    g.surveyable(*q)
                        && !g.visible(*q)
                        && !self.retry.contains_key(q)
                        && selected
                            .iter()
                            .all(|p| p.d(*q) >= (sight + 3).max(6).pow(2))
                        && !t.intel.knowledge.avoid(from, *q)
                })
                .max_by_key(|p| {
                    let priority = i32::from(Some(*p) == old) * 5200
                        + i32::from(Some(*p) == g.atlas.opposite) * 9000
                        + i32::from(seats.contains(p)) * 6000
                        + i32::from(Some(*p) == a.outlook.frontier) * 2400
                        + i32::from(Some(*p) == t.intel.directive.scout) * 7000;
                    let urgency = g.age(*p, t.w.frame).map_or(1900, |x| x.min(1700) as i32);
                    (priority + urgency - from.d(*p).isqrt() * 25, Reverse(*p))
                });
            // Lanes lead to a base that is still a guess, so visit seats first.
            let direct = lead(&g.atlas.leads, from, old, |p| {
                hunt && g.surveyable(p)
                    && !g.visible(p)
                    && self.vain.iter().all(|q| q.d(p) >= 6 * 6)
                    && !self.retry.contains_key(&p)
                    && selected.iter().all(|q| q.d(p) >= 18 * 18)
                    && !t.intel.knowledge.avoid(from, p)
            })
            .or(best.filter(|p| seats.contains(p)));
            let look = if direct.is_none() && !hunt && !probes.is_empty() && !core {
                let observer = watch::Observer {
                    from,
                    sight,
                    air,
                    old,
                };
                observer.choose(t, &selected, |at| self.retry.contains_key(&at))
            } else {
                None
            };
            if extra && look.is_none() {
                continue;
            }
            let lane_waypoint = lane_waypoint.filter(|_| direct.is_none());
            let entrance = entrance.filter(|_| direct.is_none());
            if let Some(p) = direct
                .or(look)
                .or(lane_waypoint)
                .or_else(|| entrance.map(|e| e.2))
                .or(best)
            {
                let lane = if look.is_some() || lane_waypoint.is_some() {
                    preferred
                } else {
                    entrance.map_or_else(|| selected.len() % lanes, |e| e.1)
                };
                a.assignments
                    .insert(id, Assignment::new(Role::Scout, p, 0, lane));
                selected.push(p);
                if old.is_none() {
                    self.scout_lane.set(self.scout_lane.get().wrapping_add(1));
                }
            }
            if selected.len() == n {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, options::Options, rules::tests::compile, strategic::Intel,
        tracking::Registry,
    };
    use serde_json::json;

    #[test]
    fn scouts_take_the_best_rate_and_keep_their_goal() {
        let leads = [(Cell(60, 10), 250), (Cell(20, 10), 120), (Cell(12, 10), 5)];
        let home = Cell(10, 10);
        assert_eq!(lead(&leads, home, None, |_| true), Some(Cell(20, 10)));
        // The far seat is worth the walk when it is likely enough.
        let sure = [(Cell(60, 10), 900), (Cell(20, 10), 120)];
        assert_eq!(lead(&sure, home, None, |_| true), Some(Cell(60, 10)));
        let old = Some(Cell(12, 10));
        assert_eq!(lead(&leads, home, old, |_| true), old);
        // A goal that was searched meanwhile or is taken does not hold.
        let gone = Some(Cell(40, 40));
        assert_eq!(lead(&leads, home, gone, |_| true), Some(Cell(20, 10)));
        let taken = |p: Cell| p != Cell(20, 10);
        assert_eq!(lead(&leads, home, None, taken), Some(Cell(60, 10)));
        assert_eq!(lead(&[], home, old, |_| true), None);
    }

    #[test]
    fn rush_demands_an_alternate_scout_while_the_enemy_base_is_unseen() {
        let book = compile(
            "[BuildingTypes]
1=NACNST
[NACNST]
ConstructionYard=yes
Cost=3000
Strength=1000
[InfantryTypes]
1=DOG
[DOG]
Speed=10
Sight=9
Cost=200",
        );
        let v = json!({"tick":300,"frame":4800,"rally":[10,10],"units":[],"buildings":[],"enemies":[],"neutralBuildings":[],"actions":[],"production":[],"terrain":[],"exploredTerrain":[],"maxOrdersPerStep":64,"economy":{"credits":5000,"powerOutput":100,"powerDrain":20}});
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &book);
        let mut map = Geography::default();
        map.atlas.opposite = Some(Cell(90, 20));
        let policy = Options::parse(["--tune", "fronts.rush_scouts=2"].map(Into::into))
            .unwrap()
            .policy;
        let mut intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            intel: &intel,
            ids: &ids,
            policy,
        };
        assert_eq!(demand(&t), 1);
        intel.directive.counter = crate::memory::Strategy::Rush;
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            intel: &intel,
            ids: &ids,
            policy,
        };
        assert_eq!(demand(&t), 2);
    }
    #[test]
    fn rush_belief_expires_after_the_configured_early_horizon() {
        let book = compile(
            "[BuildingTypes]
1=NACNST
[NACNST]
ConstructionYard=yes
Cost=3000
Strength=1000",
        );
        // The graded style belief has no horizon and replaces this signal.
        let args = [
            "--tune",
            "belief.rush_frame=7200",
            "--ablate",
            "style-belief",
        ];
        let policy = Options::parse(args.map(Into::into)).unwrap().policy;
        let mut map = Geography::default();
        map.atlas.opposite = Some(Cell(90, 20));
        for (frame, expected) in [(7200, true), (7216, false)] {
            let v = json!({"tick":300,"frame":frame,"rally":[10,10],"units":[],"buildings":[],"enemies":[],"neutralBuildings":[],"actions":[],"production":[],"terrain":[],"exploredTerrain":[],"maxOrdersPerStep":64,"economy":{"credits":5000,"powerOutput":100,"powerDrain":20}});
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &book);
            let mut intel = Intel::read(&w, &book, policy);
            intel.knowledge.enemies.insert(
                "foe".into(),
                crate::memory::Estimate {
                    belief: buro_strategy::belief::BeliefSummary {
                        dominant_posture: buro_strategy::belief::Posture::EarlyRush,
                        inferred_aggression_bps: 7_000,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
            let t = Turn {
                w: &w,
                map: &map,
                book: &book,
                intel: &intel,
                ids: &ids,
                policy,
            };
            assert_eq!(crate::campaign::rushing(&t), expected, "frame {frame}");
            assert_eq!(rushing(&t), expected, "frame {frame}");
            intel.directive.counter = crate::memory::Strategy::Rush;
            let t = Turn {
                w: &w,
                map: &map,
                book: &book,
                intel: &intel,
                ids: &ids,
                policy,
            };
            assert!(
                crate::campaign::rushing(&t),
                "explicit rush counter {frame}"
            );
        }
    }
}
