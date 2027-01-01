//! A supplemental scout must be cheap enough to lose. The action still
//! competes with every ordinary barracks request in the economy planner.
use super::*;
use crate::production::Production;

// Posts and field scouts share this cap. Give the last recruit a full
// survey interval before considering a replacement, even if it was lost.
const STAFF: usize = 3;
const PRICE: i32 = 250;

/// On the first free barracks order, is there time to see the approach
/// and train a defender before the unscouted column would make contact?
/// Use current legal prices and the faster of any offered basic soldiers.
pub(super) fn leads(t: &Turn, a: &Activity, p: &Production, code: &str) -> bool {
    let w = t.w;
    let d = &t.intel.directive;
    let Some(v) = d.volley else { return false };
    if v.wave.train == 0
        || v.hold.is_some()
        || t.policy.breach
        || !knowledge::SCOUT_CODES.contains(&code)
        || w.count(knowledge::SCOUT_CODES) != 0
        || w.count(knowledge::BASIC_INFANTRY_CODES) != 0
        || w.surplus.is_none_or(|n| n < 0)
        || d.local_pressure > 0
        || d.operation.recall
        || d.operation.cut_off()
        || d.operation.rush_defense.is_some()
        || a.rear_alarm.is_some()
        || a.forward.is_some()
        || t.intel.targets.iter().any(|e| e.enemy && e.danger > 0)
        || incoming(t, p, false)
    {
        return false;
    }
    let Some(goal) = glance::goal(t) else {
        return false;
    };
    let Some(barracks) = w.bases.iter().find(|b| {
        t.book.kind(b.code) == Kind::Barracks
            && b.hp != Some(0)
            && !b.can("primary_factory")
            && !a.retiring.contains(&b.pos)
    }) else {
        return false;
    };
    let Some(quote) = p.quote(t, code, "infantry") else {
        return false;
    };
    let fast = t.book.get(code, "infantry", 0, None);
    if fast.speed < glance::DOG
        || !(1..=PRICE).contains(&quote)
        || t.map.has_terrain() && !t.map.land_reachable(goal)
    {
        return false;
    }
    let leg = u64::from(barracks.pos.d(goal).isqrt() as u32) * buro_search::SCALE as u64;
    let training = |id| u64::from(p.period(t, id, "infantry", 0)) * 54;
    let arrival = training(code) + leg.div_ceil(fast.speed as u64);
    let free = w
        .cash
        .unwrap_or(0)
        .saturating_sub(p.forecast(t, 0).committed.max(0));
    let mut offered = false;
    for o in w
        .offers
        .iter()
        .filter(|o| o["kind"] == "produce" && o["category"] == "infantry")
    {
        let basic = text(o, "type");
        if !knowledge::BASIC_INFANTRY_CODES.contains(&basic) {
            continue;
        }
        offered = true;
        let s = t.book.get(basic, "infantry", 0, None);
        let Some(cost) = p.quote(t, basic, "infantry") else {
            return false;
        };
        if cost <= 0
            || s.speed <= 0
            || free < quote.saturating_add(cost.saturating_mul(v.wave.launch as i32))
            || arrival + training(basic) > leg.div_ceil(s.speed as u64)
        {
            return false;
        }
    }
    offered
}

fn established(t: &Turn, a: &Activity) -> bool {
    t.w.bases.iter().any(|&b| {
        t.book.kind(b.code) == Kind::Factory
            && b.hp.is_some_and(|hp| hp > 0)
            && !a.retiring.contains(&b.pos)
            && t.book.profile(b).factory == "vehicle"
    }) && t
        .w
        .units
        .iter()
        .filter(|&&u| {
            u.category == "vehicle"
                && u.hp.is_some_and(|hp| hp > 0)
                && t.book.has_role(u.code, UnitRole::Tank)
                && crate::valuation::line(t.book.profile(u), u.category)
        })
        .take(2)
        .count()
        == 2
}

/// A forecast alone can justify only a reachable observation. The rear
/// remains free to take the recruit if a new emergency arises in transit.
fn survey(t: &Turn, a: &Activity, sight: i32, second: bool) -> bool {
    let urgent = |p| {
        t.intel
            .knowledge
            .probes
            .iter()
            .any(|q| q.urgent() && q.at == p)
    };
    t.w.bases.iter().any(|b| {
        if t.book.kind(b.code) != Kind::Barracks
            || b.hp.is_none_or(|hp| hp <= 0)
            || a.retiring.contains(&b.pos)
            || b.can("primary_factory")
        {
            return false;
        }
        let observer = watch::Observer {
            from: b.pos,
            sight,
            air: false,
            old: None,
        };
        // The same vantage, sector and threat checks decide actual
        // dispatch. Two contacts along a single road need only one scout.
        observer
            .choose(t, &[], urgent)
            .is_some_and(|first| !second || observer.choose(t, &[first], urgent).is_some())
    })
}

impl Activity {
    /// An early search quota can exceed the number of useful bearings.
    /// Keep the first fast scout, replacements and independent probes.
    pub(crate) fn covers_hunt(&self, t: &Turn, code: &str) -> bool {
        let d = &t.intel.directive;
        let runner = t.book.get(code, "infantry", 0, None);
        hunting(t)
            && !d.operation.recall
            && d.operation.rush_defense.is_none()
            && !t.intel.knowledge.probes.iter().any(|p| p.urgent())
            && t.w
                .offers
                .iter()
                .any(|q| q["kind"] == "produce" && q["category"] == "infantry" && q["type"] == code)
            && Member::ground(t, self).any(|m| {
                m.u.category == "infantry"
                    && m.s.speed >= runner.speed
                    && !self.riders.contains_key(&m.id)
                    && t.map.land_reachable(m.u.pos)
                    && !eruption::deterred(t, m.u.code)
                    && rank(t, m.u).is_some_and(|r| r >= QUICK)
            })
            && !survey(t, self, runner.sight, true)
    }
}

/// Leave a busy barracks to its current customers. An observer already
/// expected on another line also closes the vacancy, unlike line armor.
fn incoming(t: &Turn, production: &Production, probe_only: bool) -> bool {
    let quick = probe_only || hunting(t);
    let covers = |q: &Value| {
        let code = text(q, "type");
        let cat = text(q, "category");
        cat == "infantry"
            || score(t, code, cat).is_some_and(|r| !quick || r >= QUICK)
                && (!probe_only || !Member::core_type(t.book.get(code, cat, 0, None), cat))
    };
    list(t.w.view, "production").iter().any(covers)
        || t.w
            .offers
            .iter()
            .take(256)
            .any(|q| q["kind"] == "produce" && production.requested(text(q, "type")) && covers(q))
}

pub(super) fn spare(
    t: &Turn,
    a: &Activity,
    production: &Production,
    danger: bool,
    probe_only: bool,
) -> Option<(u8, String)> {
    let w = t.w;
    let d = &t.intel.directive;
    if danger
        || w.frame <= 2400
        || w.cash? < 1600
        || d.local_pressure > 0
        || d.operation.rush_defense.is_some()
        || d.operation.recall
        || matches!(d.phase, Phase::Recover | Phase::Rebuild)
        || a.rear_alarm.is_some()
        || !w.view["exploredTerrain"].is_array()
        || probe_only
            && (!t.policy.knobs.on("scouting")
                || !t.policy.knobs.on("pickets")
                || !t.policy.knobs.on("defogger")
                || hunting(t)
                || !t.intel.knowledge.probes.iter().any(|p| !p.urgent())
                || !established(t, a))
    {
        return None;
    }
    if w.count(SCOUT) >= STAFF
        || !production.can_request("infantry")
        || SCOUT.iter().any(|code| {
            production.requested(code)
                || production
                    .last_accepted("infantry", code)
                    .is_some_and(|at| w.frame.saturating_sub(at) < REVISIT)
        })
        || incoming(t, production, probe_only)
    {
        return None;
    }

    // Reuse the dispatcher's actual roster, including retained posts and
    // previous reservations. Never invent a reservation for a later pass.
    let quick = probe_only || hunting(t);
    let mut any = false;
    let mut field = 0;
    for m in Member::ground(t, a).chain(Member::air_scouts(t, a)) {
        let Some(rate) = rank(t, m.u) else { continue };
        if (quick && rate < QUICK) || probe_only && m.core() || eruption::deterred(t, m.u.code) {
            continue;
        }
        any = true;
        if rate >= QUICK && !m.core() {
            field += 1;
            if field >= 2 {
                return None;
            }
        }
    }
    // One field scout already suffices for a single question. A second
    // can compete only after the opening, with two independent, non-urgent
    // leads and enough armour. Never count two slow riflemen as the fast
    // extra observer that the dispatcher requires.
    let second = any;
    if second
        && (hunting(t)
            || !t.policy.knobs.on("defogger")
            || t.intel
                .knowledge
                .probes
                .iter()
                .filter(|p| !p.urgent())
                .take(2)
                .count()
                < 2
            || !probe_only && !established(t, a))
    {
        return None;
    }
    w.offers
        .iter()
        .take(256)
        .filter(|o| o["kind"] == "produce" && o["category"] == "infantry")
        .filter_map(|o| {
            let code = text(o, "type");
            if !SCOUT.contains(&code) || !t.book.known(code) {
                return None;
            }
            let r = score(t, code, "infantry")?;
            let s = t.book.get(code, "infantry", 0, None);
            (r >= QUICK
                && s.detector
                && (1..=PRICE).contains(&s.price)
                && (!(probe_only || second) || survey(t, a, s.sight, second)))
            .then_some((r, code))
        })
        .max_by_key(|&(r, code)| (r, Reverse(code)))
        .map(|(_, code)| (217, code.to_owned()))
}
