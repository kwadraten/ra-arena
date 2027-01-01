//! Share a short damage reservation across separate local search scenes.
//! A reservation is a forecast for this decision only. Absent legal offers,
//! boarding, control, suicide and force-fire choices are preserved. A movement
//! may yield to a lethal shot against an approaching parasite.
use super::*;
mod parasites;
#[cfg(test)]
mod tests;
/// Predicted readiness for the next *complete* volley. This is neither a
/// launch receipt nor evidence that every intermediate shot was fired.
pub(crate) fn cycle(s: Stats, h: Hit) -> i32 {
    (0..usize::from(h.burst.saturating_sub(1))).fold(h.reload, |delay, i| {
        let raw = s.burst_delays.get(i).copied().unwrap_or(-1);
        delay.saturating_add(if raw < 0 { 4 } else { raw.max(1) })
    })
}

#[derive(Clone, Copy)]
struct Shot<'a> {
    target: OptionHit<'a>,
    time: i32,
    amount: i32,
    intervals: [i32; 3],
    hp: i32,
}
fn shot<'a>(f: &Fighter, c: OptionHit<'a>, timing: bool) -> Option<Shot<'a>> {
    let slot = f.stats.selected(&c.t.stats)?;
    if !c.t.enemy
        || c.h.damage <= 0
        || c.h.reload <= 0
        || c.h.suicide
        || c.d < c.h.min
        || slot.effect != Effect::Damage
        || slot.inaccurate
        || slot.spawner
        || slot.suicide
        || !matches!(c.intent,Intent::Offered(v)if v["kind"]=="attack")
    {
        return None;
    }
    let fixed = c.t.stats.building;
    let (width, height) = c.t.stats.footprint;
    let radius = crate::ballistics::footprint_radius((width, height), slot.arcing || !fixed);
    let gap = (c.d - c.h.range - radius).max(0);
    if gap > (if fixed { 10 } else { 4 }) * SCALE || gap > 0 && f.stats.speed <= 0 {
        return None;
    }
    let launch = f
        .ready
        .max(crate::ballistics::approach_delay(gap, f.stats.speed));
    let flight = if timing {
        slot.flight(c.d.min(c.h.range)).unwrap_or(16)
    } else {
        0
    };
    let time = launch.saturating_add(flight);
    if time > if fixed { 240 } else { 112 } {
        return None;
    }
    let amount =
        c.h.damage
            .saturating_mul(i32::from(c.h.burst.clamp(1, 4)))
            .min(100000);
    // Health is a five point display bucket. A visible 0% contact may still
    // need a shot. Round the remaining hit points up.
    let hp = crate::calibration::bucket(c.t.stats.full, c.t.object.hp.unwrap_or(100))
        .map_or(c.t.stats.full, |b| b.1);
    Some(Shot {
        target: c,
        time,
        amount,
        intervals: std::array::from_fn(|i| {
            if !timing {
                return 0;
            }
            let raw = f.stats.burst_delays[i];
            // A competing shot should not be displaced before the end
            // of an uncertain stock interval.
            if raw < 0 { 5 } else { raw.max(1) }
        }),
        hp,
    })
}

#[derive(Default)]
struct Budget {
    reserved: BTreeMap<String, Vec<(i32, i32)>>,
    slack: i32,
}
impl Budget {
    fn due(&self, c: Shot) -> i32 {
        self.by(c.target.t.object.id, c.time + self.slack)
    }

    fn by(&self, target: &str, deadline: i32) -> i32 {
        self.reserved.get(target).map_or(0, |times| {
            times
                .iter()
                .filter(|(at, _)| *at <= deadline)
                .map(|r| r.1)
                .sum()
        })
    }
    fn book(&mut self, c: Shot) {
        let impacts = self
            .reserved
            .entry(c.target.t.object.id.to_owned())
            .or_default();
        impacts.extend(c.impacts());
    }
}
impl Shot<'_> {
    fn impacts(self) -> impl Iterator<Item = (i32, i32)> {
        let mut left = self.amount;
        let mut time = self.time;
        std::iter::once(0)
            .chain(self.intervals)
            .map_while(move |interval| {
                if left <= 0 {
                    return None;
                }
                time = time.saturating_add(interval);
                let amount = self.target.h.damage.min(left);
                left -= amount;
                Some((time, amount))
            })
    }
}

struct Row<'a> {
    id: Actor,
    base: Shot<'a>,
    choices: Vec<Shot<'a>>,
    held: bool,
}
fn row<'a>(
    f: &Fighter<'a>,
    plan: &BTreeMap<Actor, Intent>,
    last: Option<&Command>,
    now: u32,
    timing: bool,
) -> Option<Row<'a>> {
    let selected = plan.get(&f.id).copied().unwrap_or(f.targets[0].intent);
    let Intent::Offered(a) = selected else {
        return None;
    };
    if a["kind"] != "attack" {
        return None;
    }
    let base = shot(
        f,
        *f.targets
            .iter()
            .find(|c| c.t.object.id == text(a, "target"))?,
        timing,
    )?;
    let held = last.is_some_and(|p| {
        p.kind == "attack" && p.held(base.target.t, f) && now.saturating_sub(p.frame) < 32
    });
    let mut choices = Vec::new();
    if !held {
        for c in f.targets.iter().take(48) {
            if c.t.object.id == base.target.t.object.id
                || c.t.center().d(base.target.t.center()) > 400
            {
                continue;
            }
            if let Some(s) = shot(f, *c, timing)
                && s.time <= base.time + if base.target.t.stats.building { 80 } else { 48 }
                && (s.target.d <= s.target.h.range || base.target.d > base.target.h.range)
            {
                choices.push(s)
            }
        }
    }
    Some(Row {
        id: f.id,
        base,
        choices,
        held,
    })
}

pub(super) fn allocate<'a>(
    combat: &Combat,
    t: &Turn,
    fighters: &[Fighter<'a>],
    plan: &mut BTreeMap<Actor, Intent<'a>>,
    strategy: &siege::Recommendation,
    a: &mut Activity,
    report: &mut Report,
) {
    if !t.policy.knobs.on("volley") || !t.policy.knobs.on("micro") || fighters.is_empty() {
        return;
    }
    let timing = t.policy.knobs.on("timing");
    let threats = parasites::incoming(t, timing);
    if fighters.len() < 2 && a.static_damage.is_empty() && threats.is_empty() {
        return;
    }
    let mut rows = fighters
        .iter()
        .take(192)
        .filter_map(|f| {
            let mut shot = row(f, plan, combat.last.get(&f.id), t.w.frame, timing)?;
            if let Some(order) = a.assignments.get(&f.id)
                && order.role == crate::fronts::Role::Advance
                && let Some(focus) = order.focus
                && shot.base.target.t.stats.building
            {
                shot.choices
                    .retain(|s| !s.target.t.stats.building || s.target.t.center() == focus);
            }
            if report.forecast.paired(f.id) {
                shot.held = true;
                shot.choices.clear();
            }
            Some(shot)
        })
        .collect::<Vec<_>>();
    // A unit whose only target is a nearly finished building must not be
    // displaced by one that could have hit three other objects.
    rows.sort_by_key(|r| {
        (
            !r.held,
            r.choices.len().min(4),
            r.base.time / 16,
            Reverse(r.base.amount),
            r.id,
        )
    });
    let mut budget = Budget {
        slack: if timing { 0 } else { 16 },
        ..Default::default()
    };
    for (alias, &amount) in &a.static_damage {
        budget.reserved.insert(alias.clone(), vec![(16, amount)]);
    }
    let mut shifted = 0;
    for r in rows {
        let used = budget.due(r.base);
        let mut chosen = r.base;
        if !r.held && used >= r.base.hp {
            let mut best = None;
            for c in r.choices {
                let remaining = c.hp - budget.due(c);
                if remaining <= 0 {
                    continue;
                }
                let eff = remaining.min(c.amount);
                let priority = c.target.score.clamp(-15000, 40000)
                    + strategy.preference(r.id, c.target.t)
                    + if c.target.t.danger > 0 { 1000 } else { 0 };
                let score = priority
                    + if remaining <= c.amount { 1200 } else { 0 }
                    + 2000 * eff / c.amount.max(1)
                    - c.time * 14;
                let key = (score, Reverse(c.time), Reverse(c.target.t.center()));
                if best.is_none_or(|b| key > b) {
                    best = Some(key);
                    chosen = c
                }
            }
            if best.is_some() {
                plan.insert(r.id, chosen.target.intent);
                shifted += 1;
            }
        }
        if t.policy.record_economy && report.volleys.len() < 96 {
            let e = chosen.target.t;
            report.volleys.push(serde_json::json!([
                r.id.0,
                r.base.target.t.object.code,
                e.object.code,
                e.center().0,
                e.center().1,
                chosen.time,
                chosen.amount,
                chosen.hp,
                budget.due(chosen),
                e.object.id != r.base.target.t.object.id
            ]));
        }
        budget.book(chosen)
    }
    if shifted > 0 {
        a.events.push("volley_split")
    }
    if !threats.is_empty() {
        parasites::screen(t, fighters, &threats, plan, &budget, a, report);
    }
}
