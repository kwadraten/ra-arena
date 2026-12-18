use super::*;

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
        || s.air && s.seats > 0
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
        .filter(|f| f.pos.d(t.w.home) > 256 && g.unscouted(f.pos, t.w.frame, 1101));
    let unvisited = candidates.by_ref().take(4).count();
    if rushing(t) && (n || t.intel.directive.scout.is_some() || unvisited > 0) {
        return t
            .policy
            .knobs
            .get(crate::params::P::FrontsRushScouts)
            .clamp(1, 4) as usize;
    }
    if unvisited >= 3 && g.atlas.opposite.is_some_and(|p| p.d(t.w.home) > 2600) {
        2
    } else {
        usize::from(n || t.intel.directive.scout.is_some() || unvisited > 0)
    }
}

pub(crate) fn request(t: &Turn) -> Option<(u8, String)> {
    let w = t.w;
    let required = demand(t);
    let rush = rushing(t);
    if required == 0
        || w.cash.unwrap_or(0) < 600
        || (!rush
            && w.frame > 2400
            && (t.intel.directive.local_pressure > 900 || w.cash.unwrap_or(0) < 1600))
    {
        return None;
    }
    let current = w
        .units
        .iter()
        .filter(|u| score(t, u.code, u.category).is_some())
        .count();
    let spares = usize::from(
        w.count_codes(t.book.codes_of_kind(Kind::Factory)) > 0
            && t.policy.knobs.on("security")
            && w.frame > 1400,
    );
    if current >= required + spares
        || list(w.view, "production")
            .iter()
            .any(|q| score(t, text(q, "type"), text(q, "category")).is_some())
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
            if s.price > w.cash.unwrap_or(0) {
                return None;
            }
            Some((rank, code))
        })
        .max_by_key(|(rank, code)| (*rank, std::cmp::Reverse(*code)))
        .map(|(_, code)| (if current == 0 { 236 } else { 217 }, code.to_owned()))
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
        if n == 0 {
            return;
        }
        let mut options = members
            .iter()
            .filter_map(|m| {
                let u = m.u;
                if a.assignments.contains_key(&m.id) || u.hp.is_some_and(|hp| hp <= 30) {
                    return None;
                }
                let score = score(t, u.code, u.category)?;
                let already = self
                    .routes
                    .get(&m.id)
                    .is_some_and(|p| p.mission.role == Role::Scout);
                Some((
                    Reverse(score + i32::from(already) * 800),
                    m.id,
                    u.pos,
                    m.s.sight,
                ))
            })
            .collect::<Vec<_>>();
        options.sort_unstable();
        let mut selected: Vec<Cell> = Vec::new();
        let g = t.map;
        for (_, id, from, sight) in options {
            let mut goals = self.surveys.clone();
            goals.extend(t.intel.directive.scout);
            goals.extend(a.outlook.frontier);
            goals.extend(g.atlas.opposite);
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
                            g.atlas.inside(p)
                                && p.d(t.w.home) > 14 * 14
                                && !g.visible(p)
                                && g.unscouted(p, t.w.frame, 640)
                                && !self.retry.contains_key(&p)
                                && !t.intel.knowledge.avoid(from, p)
                                && selected.iter().all(|q| q.d(p) >= 16)
                        })
                        .or_else(|| {
                            l.entry.filter(|&p| {
                                g.unscouted(p, t.w.frame, 640)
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
                    g.atlas.inside(*q)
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
                        + i32::from(Some(*p) == a.outlook.frontier) * 2400
                        + i32::from(Some(*p) == t.intel.directive.scout) * 7000;
                    let urgency = g.age(*p, t.w.frame).map_or(1900, |x| x.min(1700) as i32);
                    (priority + urgency - from.d(*p).isqrt() * 25, Reverse(*p))
                });
            if let Some(p) = lane_waypoint.or_else(|| entrance.map(|e| e.2)).or(best) {
                let lane = if lane_waypoint.is_some() {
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
        let policy = Options::parse(["--tune", "belief.rush_frame=7200"].map(Into::into))
            .unwrap()
            .policy;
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
                    belief: ares_strategy::belief::BeliefSummary {
                        dominant_posture: ares_strategy::belief::Posture::EarlyRush,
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
