//! Strategic airfield inputs. Reuse static routes only. Ownership, visible
//! opponents, the two armies and projected spending belong to this tick.
use super::*;

#[derive(Default)]
pub(in crate::brain) struct Fighters {
    key: Option<(u64, u32, u64, usize, layout::Signature, Vec<u32>)>,
    paths: indexmap::IndexMap<u32, f64>,
    current: Option<(f64, i32)>,
    pull: f64,
    capacity: i32,
    owned: i32,
    demand: [Option<f64>; 2],
    limits: [Option<i64>; 2],
    failed: bool,
}

struct Feedback<'a>(&'a Facts<'a>);
impl Inputs for Feedback<'_> {
    fn variable(&self, name: &str) -> Option<f64> {
        match name {
            "CashAfterT"
            | "TeamBattleGrade"
            | "EnemyBuildingLandDistance"
            | "NoEnemyLandConnection" => self.0.vars.get(name).copied(),
            _ => None,
        }
    }
}
pub(super) fn bonus(goal: f64, owned: i32, docks: i32, penalty: f64) -> f64 {
    if docks > 0 && goal > f64::from(docks) && owned >= docks {
        goal * penalty
    } else {
        0.
    }
}
fn capacity(w: &World, f: &Facts) -> i32 {
    ["GAAIRC", "AMRADR"]
        .iter()
        .map(|id| {
            f.count(id)
                * get(&w.cfg.rules, id, "NumberOfDocks")
                    .parse::<i32>()
                    .unwrap_or_default()
        })
        .sum()
}
impl Fighters {
    fn strategic(&mut self, v: &View) -> Result<(f64, i32)> {
        let own: Vec<_> = v
            .own
            .iter()
            .copied()
            .filter(|b| b.object_type == 6)
            .collect();
        let enemies: Vec<_> = v
            .enemy
            .iter()
            .copied()
            .filter(|b| b.object_type == 6)
            .collect();
        if own.is_empty() || enemies.is_empty() {
            return Ok((0., 0));
        }
        let visible: Vec<_> = enemies.iter().map(|b| b.pointer_self).collect();
        let signature: layout::Signature = v
            .snap
            .s
            .objects
            .iter()
            .filter(|b| b.object_type == 6 && live(b))
            .map(|b| {
                (
                    b.pointer_self,
                    b.unique_id,
                    b.pointer_technotypeclass,
                    b.pointer_house,
                    point(b),
                )
            })
            .collect();
        let key = (
            v.snap.s.economy_session_id,
            v.h.self_,
            v.w.spec_revision,
            v.w.ground.land.as_ptr() as usize,
            signature,
            visible,
        );
        if self.key.as_ref() != Some(&key) {
            self.paths = directions::fighter_routes(v, &own, &enemies);
            self.paths.sort_unstable_keys();
            self.key = Some(key);
        }
        // An unreachable enemy remains at infinity. Flying distance only
        // resolves equal land distances, including the island case.
        let land = |b: &Object| {
            self.paths
                .get(&b.pointer_self)
                .copied()
                .unwrap_or(f64::INFINITY)
        };
        let nearest = enemies
            .iter()
            .copied()
            .min_by_key(|b| {
                let air = own
                    .iter()
                    .map(|a| {
                        let (x, y) = super::raw(a);
                        let (u, w) = super::raw(b);
                        (x - u).hypot(y - w).to_bits()
                    })
                    .min()
                    .unwrap();
                let seat = v
                    .snap
                    .s
                    .houses
                    .iter()
                    .find(|h| h.self_ == b.pointer_house)
                    .map_or(i32::MAX, |h| h.array_index);
                (land(b).to_bits(), air, seat, b.pointer_self)
            })
            .unwrap();
        let eligible = |u: &Object| u.object_type != 6 && live(u) && v.snap.participant(u);
        let ours: Vec<_> = v
            .snap
            .s
            .objects
            .iter()
            .filter(|u| eligible(u) && directions::same_neighborhood(v, v.h.self_, u.pointer_house))
            .collect();
        let theirs: Vec<_> = v
            .enemy
            .iter()
            .copied()
            .filter(|u| eligible(u) && directions::same_neighborhood(v, nearest.pointer_house, u.pointer_house))
            .collect();
        let grade = if ours.is_empty() || theirs.is_empty() {
            0
        } else {
            match directions::defense_forecast(v, ours, theirs)? {
                Some(g @ (2 | -2)) => g,
                _ => 0,
            }
        };
        Ok((land(nearest), grade))
    }
    pub(in crate::brain) fn update(&mut self, v: &mut View) {
        self.current = None;
        self.failed = false;
        self.pull = 0.;
        self.demand = [None; 2];
        self.limits = [None; 2];
        self.capacity = capacity(v.w, &v.facts);
        self.owned = v.facts.count("BEAG") + v.facts.count("ORCA");
        let all = all_tech(v);
        if self.capacity == 0
            || (!all && v.h.faction != "Alliance")
            || v.w.ground.terrain.is_empty()
        {
            return;
        }
        let Some(row) =
            v.books.listener
                .production
                .rows(&v.w.catalog.countries, &v.h.faction, all)
                .into_iter()
                .find(|r| r.unit == "BEAG")
        else {
            return;
        };
        let (distance, grade) = match self.strategic(v) {
            Ok(ctx) => ctx,
            Err(e) => {
                self.failed = true;
                eprintln!("fighter prediction h={} f={}: {e}", v.h.array_index, v.f);
                return;
            }
        };
        v.facts.vars.insert("EnemyBuildingLandDistance", distance);
        v.facts.vars.insert("TeamBattleGrade", f64::from(grade));
        self.current = Some((distance, grade));
        if let Some(n) = row.score(&Feedback(&v.facts), 0) {
            self.pull = bonus(
                n.floor().max(0.),
                self.owned,
                self.capacity,
                row.penalty,
            );
        }
    }
    pub(in crate::brain) fn pull(&self, id: &str) -> f64 {
        if id == "GAAIRC" {
            self.pull
        } else {
            0.
        }
    }
    pub(super) fn evaluated(&mut self, ev: &Evaluation) {
        self.demand = ["BEAG", "ORCA"].map(|id| ev.scores.get(id).copied());
        self.limits = ["BEAG", "ORCA"].map(|id| ev.limits.get(id).copied().flatten());
    }
    pub(super) fn trace(&self) -> Option<serde_json::Value> {
        if self.capacity == 0 && !self.failed {
            return None;
        }
        Some(
            serde_json::json!({"docks":self.capacity,"owned":self.owned,"pull":self.pull,
            "distance":self.current.map(|p|p.0),"no_route":self.current.is_some_and(|p|p.0.is_infinite()),
            "grade":self.current.map(|p|p.1),"failed":self.failed,
            "demand":{"BEAG":self.demand[0],"ORCA":self.demand[1]},
            "limits":{"BEAG":self.limits[0],"ORCA":self.limits[1]}}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn feedback_requires_actual_full_capacity_and_excess_demand() {
        assert_eq!(bonus(5., 4, 4, 10.), 50.);
        for (n, owned, docks) in [(4, 4, 4), (5, 3, 4), (5, 0, 0), (5, 5, 8)] {
            assert_eq!(bonus(f64::from(n), owned, docks, 10.), 0.);
        }
        assert_eq!(bonus(7., 6, 6, 3.5), 24.5);
        assert_eq!(bonus(2147483649., 4, 4, 10.), 21474836490.);
    }
}
