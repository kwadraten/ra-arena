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
        focus: Option<Cell>,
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
        if let Some(site) = focus
            && let Some(target) = forces::objective(t, self.foes, Some(site))
            && target.pos.d(site) < 324
        {
            if target.pos == center {
                return main;
            }
            let mut active = self.assess(t, Some(target));
            active.0.capital = Some(center);
            active.0.capital_requirement = main_need;
            return active;
        }
        let Some(map) = self.survey else { return main };
        let spare = available.saturating_sub(usize::from(available >= 6));
        let Some(cap) = capital else { return main };
        let main_score = Self::score(t, self.foes, &main.0, cap, spare).unwrap_or(0);
        let capital_margin = if main.0.open && main_need <= spare && main_score > 0 {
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
