//! Evaluate the main concentration first. If it is unaffordable, compare
//! reachable exposed producers in *other* districts. An adjacent power
//! plant is not a reason to bypass a defended capital's minimum strength.
use super::*;
pub(super) struct Approach<'a> {
    pub tank: Stats,
    pub army: &'a [Cell],
    pub survey: Option<&'a Survey>,
    pub foes: &'a [Sighting<'a>],
}
impl Approach<'_> {
    fn assess(&self, t: &Turn, target: Option<&Sighting>) -> (Enemy, i32, bool) {
        let goal = target
            .map(|e| e.pos)
            .or(t.intel.directive.objective)
            .or(t.map.atlas.opposite);
        let mut near = 1000;
        let mut arrival = 0;
        let mut blocked = false;
        if let Some(p) = goal {
            let mut distances = self.army.iter().map(|q| q.d(p).isqrt()).collect::<Vec<_>>();
            distances.sort_unstable();
            near = distances.first().copied().unwrap_or(1000);
            let median = distances
                .get(distances.len() / 2)
                .copied()
                .unwrap_or(t.w.home.d(p).isqrt());
            arrival = (median * SCALE - self.tank.primary.range).max(0) / self.tank.speed.max(1);
            let island_blocked = t.policy.maritime()
                && t.policy.knobs.on("runtime-island")
                && t.intel.directive.opening == crate::campaign::Opening::Island
                && !t.map.land_reachable(p);
            blocked = (t.map.has_terrain() && self.survey.is_some_and(|s| !s.reachable(p)))
                || island_blocked;
        }
        (
            forces::estimate(t, self.foes, self.tank, target, arrival, self.survey),
            near,
            blocked,
        )
    }
    pub(super) fn weakness(t: &Turn, foes: &[Sighting], pos: Cell, owner: &str) -> i32 {
        let radius = t
            .policy
            .knobs
            .get(crate::params::P::OperationsWeaknessRadius)
            .clamp(4, 64);
        let decay = t
            .policy
            .knobs
            .get(crate::params::P::OperationsWeaknessDecay)
            .max(60) as u32;
        let base = t
            .policy
            .knobs
            .get(crate::params::P::OperationsWeaknessBase)
            .max(0);
        let mut pressure = 0i64;
        for c in t.intel.knowledge.contacts.iter().take(512) {
            if c.fixed || c.owner != owner || c.cell.d(pos) > radius * radius {
                continue;
            }
            let age = t.w.frame.saturating_sub(c.seen).min(decay);
            let value = if c.value > 0 {
                c.value
            } else {
                crate::valuation::strength(
                    t.book.get(&c.code, &c.category, 0, None),
                    c.health.clamp(1, 100),
                )
            };
            pressure += i64::from(value) * i64::from(decay - age) / i64::from(decay);
        }
        let fixed = foes
            .iter()
            .filter(|e| e.fixed && e.owner == owner && e.pos.d(pos) <= radius * radius)
            .map(|e| i64::from(e.force()))
            .sum::<i64>();
        let penalty = (pressure / 4 + fixed / 8).clamp(0, 4000) as i32;
        (base - penalty).clamp(-4000, base)
    }
    fn bonus(t: &Turn, e: &Sighting) -> i32 {
        let kind = t.book.kind(e.name);
        if kind == Kind::ConYard {
            crate::knowledge::objective_value(kind, t.policy.knobs.on("technology"))
        } else if matches!(kind, Kind::Factory | Kind::Superweapon) || SUPER.contains(&e.name) {
            2400
        } else if matches!(kind, Kind::Refinery) || TECH.contains(&e.name) || e.stats.income > 0 {
            1800
        } else if matches!(kind, Kind::Barracks | Kind::Lab) || e.stats.power > 0 {
            1100
        } else {
            0
        }
    }
    fn score(
        t: &Turn,
        foes: &[Sighting],
        loc: &Enemy,
        target: &Sighting,
        available: usize,
    ) -> Option<i64> {
        let gate = loc.input.require()?;
        if !gate.sufficient || gate.units > available {
            return None;
        }
        let bonus = Self::bonus(t, target);
        if bonus == 0 && loc.value <= 0 {
            return None;
        }
        let odds = if loc.prediction.win_prob_bps > 0 {
            i64::from(loc.prediction.win_prob_bps)
        } else if gate.sufficient {
            6500
        } else {
            2500
        };
        let weakness = Self::weakness(t, foes, target.pos, target.owner);
        let value = i64::from((loc.value.clamp(0, 12000) + bonus + weakness).max(0));
        Some(value * odds / (i64::from(loc.input.travel.max(60))))
    }
    pub(super) fn choose(
        &self,
        t: &Turn,
        available: usize,
        focus: Option<history::Focus<'_>>,
    ) -> (Enemy, i32, bool) {
        let capital = forces::objective(t, self.foes, None);
        let mut main = self.assess(t, capital);
        let Some(center) = main.0.goal else {
            return main;
        };
        let main_need = main
            .0
            .input
            .require()
            .filter(|n| n.sufficient)
            .map_or(129, |n| n.units);
        main.0.capital = Some(center);
        main.0.capital_requirement = main_need;
        if let Some(prior) = focus
            && let Some(target) = forces::objective(t, self.foes, focus)
            && prior.matches(target)
        {
            if target.pos == center {
                if !main.2 {
                    return main;
                }
            } else {
                let mut active = self.assess(t, Some(target));
                if !active.2 {
                    active.0.capital = Some(center);
                    active.0.capital_requirement = main_need;
                    return active;
                }
            }
        }
        let Some(map) = self.survey else { return main };
        let spare = available.saturating_sub(usize::from(available >= 6));
        let Some(cap) = capital else { return main };
        // A disconnected capital is still a strategic reference, but
        // cannot win a valuation contest against a reachable objective.
        let main_score = if main.2 || !main.0.open {
            0
        } else {
            Self::score(t, self.foes, &main.0, cap, spare).unwrap_or(0)
        };
        let capital_margin = if main_score > 0 {
            i64::from(
                t.policy
                    .knobs
                    .get(crate::params::P::OperationsAlternativeMarginPct)
                    .clamp(100, 1000),
            )
        } else {
            100
        };
        let mut targets = self
            .foes
            .iter()
            .filter(|e| {
                e.fixed
                    && e.seen
                    && !e.stats.naval
                    && e.pos.d(center) > 100
                    && e.pos.d(t.w.home) > 100
                    && t.map.atlas.inside(e.pos)
            })
            .collect::<Vec<_>>();
        targets.sort_by_key(|e| (Reverse(Self::bonus(t, e)), e.pos));
        let mut best: Option<(i64, (Enemy, i32, bool))> = None;
        let mut considered = Vec::<Cell>::new();
        for target in targets {
            if target.pos == center || considered.iter().any(|p| p.d(target.pos) <= 12 * 12) {
                continue;
            }
            if map.site(target.pos).is_none() {
                continue;
            }
            if considered.len() >= 6 {
                break;
            }
            considered.push(target.pos);
            let loc = self.assess(t, Some(target));
            if loc.2 || !loc.0.open {
                continue;
            }
            let Some(score) = Self::score(t, self.foes, &loc.0, target, spare) else {
                continue;
            };
            if score * 100 > main_score * capital_margin
                && best.as_ref().is_none_or(|(v, _)| score > *v)
            {
                best = Some((score, loc));
            }
        }
        let mut selected = best.map_or(main, |(_, v)| v);
        selected.0.capital = Some(center);
        selected.0.capital_requirement = main_need;
        selected.0.alternatives = considered.len();
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
    };

    #[test]
    fn operation_owner_prevents_a_neighbor_inheriting_a_wave() {
        let view = json!({"tick":301,"frame":4816,"rally":[10,10],"maxOrdersPerStep":64,
        "buildings":[{"id":"base","type":"NACNST","category":"building","x":5,"y":10}],
        "units":[],"actions":[],"production":[],"terrain":[],"exploredTerrain":[],
        "neutralBuildings":[],"enemies":[
            {"id":"side","type":"NAPOWR","owner":"blue","category":"building","x":43,"y":20,"health":100},
            {"id":"yard","type":"NACNST","owner":"green","category":"building","x":72,"y":20,"health":100}
        ]});
        let w = World::read(&view).unwrap();
        let b = compile(
            "[BuildingTypes]\n20=NACNST\n21=NAPOWR\n[NACNST]\nConstructionYard=yes\nStrength=1000\nCost=3000\n[NAPOWR]\nStrength=600\nCost=500\nPower=150\n[VehicleTypes]\n20=HTNK\n[HTNK]\nSpeed=6\nStrength=400\nCost=900\nPrimary=Gun",
        );
        let ids = Registry::default().advance(&w, &b);
        let intel = Intel::read(&w, &b, Default::default());
        let t = Turn {
            w: &w,
            book: &b,
            ids: &ids,
            intel: &intel,
            map: &Geography::default(),
            policy: Default::default(),
        };
        let tank = b.get("HTNK", "vehicle", 0, None);
        let foes = forces::scan(&t, tank);
        let approach = Approach {
            tank,
            army: &[],
            survey: None,
            foes: &foes,
        };
        assert_eq!(approach.choose(&t, 4, None).0.owner, "green");
        for (owner, expected) in [("red", "green"), ("blue", "blue"), ("", "blue")] {
            let mut history = history::Record::default();
            let mut order = Directive {
                goal: Some(Cell(42, 20)),
                ..Default::default()
            };
            order.allocation.now.assault = true;
            order.enemy.owner = owner.to_owned();
            history.issued(4800, &order, 1, 3600, 22, Default::default());
            let (enemy, _, _) = approach.choose(&t, 4, history.focus());
            assert_eq!(enemy.owner, expected, "previous owner {owner:?}");
        }
    }
}
