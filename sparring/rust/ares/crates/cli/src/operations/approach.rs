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
            blocked = t.map.has_terrain() && self.survey.is_some_and(|s| !s.reachable(p));
        }
        (
            forces::estimate(t, self.foes, self.tank, target, arrival, self.survey),
            near,
            blocked,
        )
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
        let spare = available.saturating_sub(usize::from(available >= 6));
        if spare < 3 || !main.2 && main.0.open && main_need <= spare {
            return main;
        }
        let Some(map) = self.survey else { return main };
        let mut alternatives = self
            .foes
            .iter()
            .filter(|e| {
                e.fixed
                    && e.seen
                    && !e.stats.naval
                    && e.pos.d(center) > 26 * 26
                    && e.pos.d(t.w.home) > 100
                    && t.map.atlas.inside(e.pos)
            })
            .filter_map(|e| {
                let kind = t.book.kind(e.name);
                let bonus = if matches!(kind, Kind::Factory | Kind::Superweapon)
                    || SUPER.contains(&e.name)
                {
                    2400
                } else if matches!(kind, Kind::Refinery)
                    || TECH.contains(&e.name)
                    || e.stats.income > 0
                {
                    1800
                } else if matches!(kind, Kind::Barracks | Kind::Lab) || e.stats.power > 0 {
                    1100
                } else {
                    return None;
                };
                let district = map.site(e.pos)?;
                let approach = district.approach.max(district.hazard);
                if approach > spare as i32 * self.tank.price / 2 {
                    return None;
                }
                let benefit =
                    bonus + price(e.stats).min(5000) - district.distance * 25 - approach / 2;
                (benefit > 0).then_some((benefit, e))
            })
            .collect::<Vec<_>>();
        alternatives.sort_by_key(|(s, e)| (Reverse(*s), e.pos));
        let mut best = None;
        let mut considered = Vec::<Cell>::new();
        for (benefit, target) in alternatives {
            if considered.iter().any(|p| p.d(target.pos) <= 12 * 12) {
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
            let Some(gate) = loc.0.input.require() else {
                continue;
            };
            if !gate.sufficient || gate.units > spare {
                continue;
            }
            let score = benefit + loc.0.value.min(9000) / 3 - gate.cost / 3;
            if score > 0 && best.as_ref().is_none_or(|(v, _)| score > *v) {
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
