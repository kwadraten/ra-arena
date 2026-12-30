//! Compare reachable structures, their counterfire and the time an engineer
//! or a reserve defense could buy. Only a current attack offer is eligible.
//! Hidden queues are stress cases. No inference here supplies an action ID.
use super::*;
mod approach;
use crate::{
    breach::{self, Fire, Guard, Kind, Site, Unit},
    options::Focus,
    params::P,
    production::period_for,
};
pub(super) use approach::distance as structure_distance;

type Offers<'a> = BTreeMap<Actor, OptionHit<'a>>;
#[derive(Default)]
pub(super) struct Recommendation<'a> {
    pub primary: Offers<'a>,
    fallback: Offers<'a>,
    hold: BTreeSet<Actor>,
    commit: BTreeSet<Actor>,
    joining: BTreeSet<Actor>,
}

fn usable(f: &Fighter, c: OptionHit) -> bool {
    c.t.enemy
        && building(c.t.object)
        && c.t.stats.building
        && !f.stats.air
        && !f.stats.naval
        && !f.stats.building
        && f.stats.primary.effect == Effect::Damage
        && !f.stats.primary.inaccurate
        && !c.h.suicide
        && c.h.damage > 0
        && c.h.reload > 0
        && c.d <= c.h.range + 10 * SCALE
        && matches!(c.intent,Intent::Offered(o) if o["kind"]=="attack")
}
fn salvo(h: Hit, ready: i32) -> Fire {
    if h.damage <= 0 || h.reload <= 0 || h.suicide || ready > 720 {
        return Fire::default();
    }
    Fire {
        damage: h
            .damage
            .saturating_mul(i32::from(h.burst.max(1)))
            .min(100000),
        reload: h.reload,
        ready: ready.max(0),
        range: h.range,
    }
}
fn attack_time(f: &Fighter, c: OptionHit) -> Fire {
    if !usable(f, c) {
        return Fire::default();
    }
    let (d, gap) = approach::distance(
        f.u.pos,
        c.t.center(),
        c.t.stats.footprint,
        f.stats.primary.arcing,
        c.h.range,
    );
    if d < c.h.min || gap > 0 && f.stats.speed == 0 {
        return Fire::default();
    }
    let approach = crate::ballistics::approach_delay(gap, f.stats.speed);
    let aim = crate::ballistics::aim_delay(f.stats.primary.inviso);
    salvo(c.h, approach.max(f.ready) + aim)
}
fn class(book: &Book, t: Target) -> Kind {
    match book.kind(t.object.code) {
        crate::rules::Kind::ConYard => Kind::Yard,
        crate::rules::Kind::Factory => Kind::Factory,
        crate::rules::Kind::Barracks => Kind::Barracks,
        _ if t.stats.income > 0 => Kind::Oil,
        _ if t.stats.power > 0 => Kind::Power,
        _ if t.danger > 0 => Kind::Defense,
        _ => Kind::Other,
    }
}

fn same_owner(x: Target, y: Target) -> bool {
    x.enemy && y.enemy && text(x.object.raw, "owner") == text(y.object.raw, "owner")
}

fn count(t: &Turn, e: Target, group: &[&str]) -> usize {
    let visible = t
        .intel
        .targets
        .iter()
        .filter(|f| same_owner(**f, e) && group.contains(&f.object.code))
        .count();
    let known = t
        .intel
        .knowledge
        .contacts
        .iter()
        .filter(|f| {
            f.fixed
                && f.quality >= 35
                && f.owner == text(e.object.raw, "owner")
                && group.contains(&f.code.as_str())
        })
        .count();
    visible.max(known)
}

fn count_kind(t: &Turn, e: Target, kind: crate::rules::Kind) -> usize {
    let codes = t.book.codes_of_kind(kind);
    let visible = t
        .intel
        .targets
        .iter()
        .filter(|f| same_owner(**f, e) && codes.iter().any(|c| c.as_str() == f.object.code))
        .count();
    let known = t
        .intel
        .knowledge
        .contacts
        .iter()
        .filter(|f| {
            f.fixed
                && f.quality >= 35
                && f.owner == text(e.object.raw, "owner")
                && codes.iter().any(|c| c == &f.code)
        })
        .count();
    visible.max(known)
}

fn repairman(t: &Turn, site: Target) -> Option<i32> {
    let (w, h) = site.stats.footprint;
    t.intel
        .targets
        .iter()
        .filter(|g| same_owner(**g, site) && g.stats.engineer && g.stats.speed > 0)
        .filter_map(|g| {
            let dx = (g.center().0 - site.center().0).clamp(0, w.max(1) - 1);
            let dy = (g.center().1 - site.center().1).clamp(0, h.max(1) - 1);
            let near = Cell(site.center().0 + dx, site.center().1 + dy);
            let eta = (point(g.center()).distance(point(near)) - SCALE).max(0) / g.stats.speed + 16;
            (eta <= 720).then_some(eta)
        })
        .min()
}

/// Only plausible when the observed side controls compatible producers.
/// The reported fire is a counterfactual shot against this group's armor.
fn reserve(t: &Turn, e: Target, group: &[&Fighter]) -> Option<Fire> {
    if !e.stats.base_normal
        && !t
            .intel
            .targets
            .iter()
            .any(|b| same_owner(e, *b) && b.stats.base_normal && b.center().d(e.center()) <= 64)
    {
        return None;
    }
    let mut best = None;
    let mut rate = 0;
    for (barracks, code) in crate::knowledge::barracks_emplacements() {
        if count(t, e, &[barracks]) == 0 || !t.book.known(code) || !t.book.permitted(code) {
            continue;
        }
        let s = t.book.get(code, "building", 0, None);
        if !s.building || s.primary.base <= 0 {
            continue;
        }
        for f in group {
            let h = s.hit(&f.stats);
            let shot = salvo(h, 16 + t.book.builds.clamp(0, 240));
            if shot.damage == 0 || shot.range <= 0 {
                continue;
            }
            let nominal = shot.damage * 100 / shot.reload.max(1);
            if nominal > rate {
                rate = nominal;
                best = Some(shot)
            }
        }
    }
    best
}

fn last_of(t: &Turn, e: Target, kind: Kind) -> bool {
    match kind {
        Kind::Factory => count_kind(t, e, crate::rules::Kind::Factory) == 1,
        Kind::Barracks => count_kind(t, e, crate::rules::Kind::Barracks) == 1,
        Kind::Yard => count_kind(t, e, crate::rules::Kind::ConYard) == 1,
        _ => false,
    }
}

fn value_denial(a: &Activity, e: Target) -> (i32, i32) {
    let price = price(e.stats);
    let air = a
        .air_targets
        .get(e.object.id)
        .copied()
        .unwrap_or(0)
        .clamp(0, 2600);
    // The base targeting prior already prices ordinary production denial.
    // Take the larger estimate instead of paying twice for the same outage.
    let denial = e
        .disruption
        .denial
        .max(e.value - price)
        .max(if e.would_cut_power { 900 } else { 0 })
        .max(0);
    (
        (price.min(e.value) + e.chain).clamp(0, 60000),
        (denial + air).clamp(0, 6000),
    )
}

fn material_base(t: &Turn, a: &Activity, e: Target, team: &[&Fighter]) -> Site {
    let kind = class(t.book, e);
    let last = last_of(t, e, kind);
    let repair = if e.stats.click_repair && t.book.repair_period > 0 {
        t.book.repair_step.saturating_mul(100) / t.book.repair_period
    } else {
        0
    };
    let (value, denial) = value_denial(a, e);
    Site {
        pos: e.center(),
        hp: approach::upper(e.stats.full, e.object.hp),
        full: e.stats.full,
        value,
        denial,
        kind,
        last,
        terminal: false,
        repair,
        engineer: repairman(t, e),
        bunker: reserve(t, e, team),
        unlock: 0,
    }
}

// A defense blocks the follow-on force from reaching the structures behind it.
// Price that passage when no explicit second target is modeled; an explicit
// next target earns its own reward instead.
fn follow_unlock(t: &Turn, a: &Activity, e: Target) -> i32 {
    let owner = text(e.object.raw, "owner");
    let radius = t.policy.knobs.get(P::BreachFollowRadius).max(0);
    let radius = radius.saturating_mul(radius);
    let mut best = 0;
    for f in t.intel.targets.iter().copied().take(160) {
        if f.object.id == e.object.id
            || !same_owner(f, e)
            || !f.stats.building
            || f.center().d(e.center()) > radius
            || a.assault_sites.contains(&f.center())
            || text(f.object.raw, "owner") != owner
        {
            continue;
        }
        let kind = class(t.book, f);
        if kind == Kind::Defense || !f.acceptable_blast() {
            continue;
        }
        let last = last_of(t, f, kind);
        let (value, denial) = value_denial(a, f);
        let model = Site {
            kind,
            last,
            value,
            denial,
            ..Site::default()
        };
        best = best.max(breach::potential(model));
    }
    best
}

fn material(t: &Turn, a: &Activity, e: Target, team: &[&Fighter]) -> Site {
    let mut site = material_base(t, a, e, team);
    if site.kind == Kind::Defense {
        site.unlock = follow_unlock(t, a, e);
    }
    site
}

pub(super) fn producer(t: &Turn, e: Target) -> Option<(Stats, i32)> {
    let (code, category, producers) = crate::knowledge::producer(e.object.code)?;
    if !t.book.known(code) || !t.book.permitted(code) {
        return None;
    }
    let s = t.book.get(code, category, 0, None);
    let period = period_for(t.book, s, count_kind(t, e, producers).min(8), (1, 0));
    if period == 0 || !s.cost_known || s.speed <= 0 {
        return None;
    }
    // Stress case: one order halfway through its queue, without assuming
    // a particular enemy balance, factory selection or delivery.
    Some((s, 16 + (period as i32 * 54).min(1440) / 2))
}

#[derive(Clone, Copy)]
struct Defender {
    pos: Cell,
    stats: Stats,
    source: Option<usize>,
    delay: i32,
}
fn counter(g: Defender, site: Target, f: &Fighter, order: Fire) -> Option<Fire> {
    if order.damage == 0 {
        return None;
    }
    let h = g.stats.hit(&f.stats);
    if h.damage <= 0 || h.range <= 0 || h.suicide {
        return None;
    }
    let origin = point(f.u.pos);
    let center = |pos: Cell, s: Stats| {
        let mut p = point(pos);
        if s.building {
            p.0 += (s.footprint.0 - 1) * SCALE / 2;
            p.1 += (s.footprint.1 - 1) * SCALE / 2;
        }
        p
    };
    let aim = center(site.center(), site.stats);
    let guard = center(g.pos, g.stats);
    let (d, gap) = structure_distance(
        f.u.pos,
        site.center(),
        site.stats.footprint,
        f.stats.primary.arcing,
        order.range,
    );
    let steps = ((gap + SCALE - 1) / SCALE).clamp(1, 16);
    let mut ready = 100000;
    for i in 0..=steps {
        let travel = gap * i / steps;
        let at = buro_search::Point(
            origin.0 + (aim.0 - origin.0) * travel / d.max(1),
            origin.1 + (aim.1 - origin.1) * travel / d.max(1),
        );
        let distance = guard.distance(at);
        let missing = (distance - h.range).max(h.min - distance).max(0);
        if missing > 0 && g.stats.speed == 0 {
            continue;
        }
        let arrival = missing / g.stats.speed.max(1) + g.delay;
        let entry = travel / f.stats.speed.max(1);
        if i == steps || arrival <= entry + SCALE / f.stats.speed.max(1) {
            ready = ready.min(arrival.max(entry) + 16);
        }
    }
    let shot = salvo(h, ready);
    (shot.damage > 0).then_some(shot)
}

fn responses(t: &Turn, sites: &[Target], team: &[&Fighter], fire: &[Fire]) -> Vec<Guard> {
    let mut source = Vec::new();
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.danger > 0)
        .take(160)
    {
        if !team.iter().any(|m| e.center().d(m.u.pos) < 576) {
            continue;
        }
        let same = sites.iter().position(|s| s.object.id == e.object.id);
        source.push(Defender {
            pos: e.center(),
            stats: e.stats,
            source: same,
            delay: 0,
        });
    }
    source.sort_by_key(|g| {
        team.iter()
            .map(|f| point(g.pos).distance(point(f.u.pos)) - g.stats.hit(&f.stats).range)
            .min()
    });
    for &e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.stats.building)
        .take(160)
    {
        if team.iter().any(|m| e.center().d(m.u.pos) < 576)
            && let Some((s, delay)) = producer(t, e)
        {
            source.push(Defender {
                pos: e.center(),
                stats: s,
                source: sites.iter().position(|s| s.object.id == e.object.id),
                delay,
            })
        }
    }
    // Retain one compact row per actual useful pairing. No shared id ever
    // fires more than once per reload, even when it can reach both sites.
    let mut guards = vec![];
    for (id, g) in source.into_iter().take(24).enumerate() {
        let start = guards.len();
        for (j, &e) in sites.iter().enumerate() {
            for (i, f) in team.iter().enumerate() {
                if let Some(shot) = counter(g, e, f, fire[i * sites.len() + j]) {
                    if guards.len() == breach::MAX_GUARDS {
                        guards.truncate(start);
                        return guards;
                    }
                    guards.push(Guard {
                        site: j,
                        unit: i,
                        id,
                        fire: shot,
                        source: g.source,
                        min_case: usize::from(g.delay > 0),
                    });
                }
            }
        }
    }
    guards
}

fn offer<'a>(f: &Fighter<'a>, e: Target) -> Option<OptionHit<'a>> {
    f.targets
        .iter()
        .find(|x| x.t.object.id == e.object.id && usable(f, **x))
        .copied()
}

fn emergency(f: &Fighter, c: OptionHit) -> bool {
    if !c.t.enemy || building(c.t.object) {
        return false;
    }
    let reply = c.t.stats.hit(&f.stats);
    c.d <= c.h.range + SCALE
        && (c.t.stats.engineer
            || c.t.stats.demolition
            || c.t.stats.can_parasite(&f.stats)
            || c.t.stats.can_control(&f.stats)
            || reply.damage > 0
                && (c.d <= reply.range + SCALE || reply.damage >= f.stats.hp(f.u) / 2))
}

fn select_sites<'a>(
    t: &Turn<'_, 'a>,
    mut ranked: Vec<(usize, i32, Target<'a>)>,
) -> Vec<Target<'a>> {
    let max = breach::MAX_SITES;
    if ranked.len() <= max {
        return ranked.into_iter().map(|x| x.2).collect();
    }
    let keep = max.saturating_sub(2);
    let mut picked: Vec<_> = ranked.drain(..keep).collect();
    ranked.sort_by_key(|(n, v, e)| {
        (
            Reverse(crate::knowledge::assault_value(t.book.kind(e.object.code))),
            Reverse(*n),
            Reverse(*v),
            e.center(),
        )
    });
    picked.extend(ranked.into_iter().take(max - picked.len()));
    picked.into_iter().map(|x| x.2).collect()
}

impl<'a> Recommendation<'a> {
    fn group(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &Activity,
        members: &[&Fighter<'a>],
        anchor: Target<'a>,
        report: &mut Report,
    ) {
        // Keep out-of-sector candidates private to the estimator until a
        // viable attack wins. A rejected plan must not leak to the fallback.
        let extras = members
            .iter()
            .map(|f| approach::extend(t, a, f, Some(anchor)))
            .collect::<Vec<_>>();
        let expanded = members
            .iter()
            .zip(&extras)
            .map(|(&f, x)| x.as_ref().unwrap_or(f))
            .collect::<Vec<_>>();
        let team = expanded.as_slice();
        let mut options = BTreeMap::new();
        for f in team {
            for &c in f.targets.iter().take(48) {
                if !usable(f, c)
                    || !same_owner(c.t, anchor)
                    || c.t.center().d(anchor.center()) > 324
                {
                    continue;
                }
                let pref = c
                    .score
                    .max(0)
                    .saturating_add(if c.t.object.id == anchor.object.id {
                        2000
                    } else {
                        0
                    });
                let row = options.entry(c.t.object.id).or_insert((0, 0, c.t));
                row.0 += 1;
                row.1 = row.1.max(pref);
            }
        }
        let mut ranked = options.into_values().collect::<Vec<_>>();
        ranked.sort_by_key(|(n, v, e)| (Reverse(*n), Reverse(*v), e.center()));
        // Bound the number of objective pairs even for a packed base, but keep
        // room for the highest-value follow-on structures behind a defense.
        let sites = select_sites(t, ranked);
        if sites.is_empty() {
            return;
        }
        let units = team
            .iter()
            .map(|f| Unit {
                hp: f.stats.hp(f.u),
                value: price(f.stats),
                speed: f.stats.speed,
            })
            .collect::<Vec<_>>();
        let models = sites
            .iter()
            .map(|&e| material(t, a, e, team))
            .collect::<Vec<_>>();
        let mut fire = Vec::with_capacity(units.len() * models.len());
        for f in team {
            for &e in &sites {
                fire.push(offer(f, e).map_or_else(Fire::default, |c| attack_time(f, c)))
            }
        }
        let guards = responses(t, &sites, team, &fire);
        let choice = breach::plan(&units, &models, &fire, &guards);
        let short = choice.first.is_some_and(|i| {
            members.iter().zip(team).any(|(f, g)| {
                (self.joining.contains(&f.id) || offer(f, sites[i]).is_none())
                    && offer(g, sites[i]).is_some()
            })
        });
        let admitted = !short || approach::safe(choice, team.len());
        if t.policy.record_economy {
            let label = |i: usize| {
                let e = sites[i];
                (e.object.code, e.center().0, e.center().1)
            };
            report.breach.push(serde_json::json!({
                "actors":team.iter().map(|f|f.id.0).collect::<Vec<_>>(),
                "sites":models.iter().enumerate().map(|(i,m)|(label(i),m.hp,m.denial,m.engineer,m.bunker.is_some())).collect::<Vec<_>>(),
                "first":choice.first.map(label),"next":choice.next.map(label),
                "eta":choice.eta,"score":choice.score,"cases":choice.score_by_case,
                "approach":short,"admitted":admitted,
                "loss":choice.loss,"risk":choice.risk,"survivors":choice.survivors,
                "guards":guards.iter().map(|g|g.id).collect::<BTreeSet<_>>().len()
            }));
        }
        if !admitted {
            return;
        }
        for (i, f) in team.iter().enumerate() {
            if f.targets.iter().any(|&x| emergency(f, x)) {
                continue;
            }
            if let Some(j) = choice.first {
                if let Some(x) = offer(f, sites[j])
                    && fire[i * models.len() + j].damage > 0
                {
                    self.primary.insert(f.id, x);
                    // Do not let the local simulator split a short, safe
                    // stationary volley by moving some actors back to rally.
                    // Leave dodges and emergency intercepts available.
                    if short
                        && choice.loss == 0
                        && choice.score_by_case.iter().all(|&v| v > 0)
                        && a.assignments
                            .get(&f.id)
                            .is_some_and(|q| q.role == crate::fronts::Role::Rally)
                        && !guards
                            .iter()
                            .any(|g| g.min_case == 0 && g.unit == i && g.site == j)
                    {
                        self.commit.insert(f.id);
                    }
                    if let Some(k) = choice.next
                        && let Some(y) = offer(members[i], sites[k])
                    {
                        self.fallback.insert(f.id, y);
                    }
                }
            } else if t.intel.directive.phase != crate::campaign::Phase::Finish
                && guards
                    .iter()
                    .any(|g| g.unit == i && g.min_case == 0 && g.fire.ready <= 160)
                && f.targets[0].d > f.targets[0].h.range
                && f.u.can("march")
            {
                self.hold.insert(f.id);
            }
        }
    }
    pub(super) fn prepare(
        t: &Turn<'_, 'a>,
        a: &Activity,
        fighters: &mut Vec<Fighter<'a>>,
        report: &mut Report,
    ) -> Self {
        let mut result = Self::default();
        if t.policy.focus != Focus::Adaptive || !t.policy.knobs.on("breach") {
            return result;
        }
        let mut used = BTreeSet::new();
        result.joining = approach::join(t, a, fighters);
        let mut regions = 0;
        for seed in fighters.iter().take(80) {
            if used.contains(&seed.id) {
                continue;
            }
            let Some(anchor) = seed.targets.iter().find(|c| usable(seed, **c)).map(|c| c.t) else {
                continue;
            };
            let team = fighters
                .iter()
                .take(96)
                .filter(|f| {
                    !used.contains(&f.id)
                        && f.u.pos.d(seed.u.pos) <= 144
                        && f.targets.iter().any(|c| {
                            usable(f, *c)
                                && same_owner(c.t, anchor)
                                && c.t.center().d(anchor.center()) <= 324
                        })
                })
                .take(breach::MAX_UNITS)
                .collect::<Vec<_>>();
            if team.is_empty() {
                continue;
            }
            used.extend(team.iter().map(|m| m.id));
            result.group(t, a, &team, anchor, report);
            regions += 1;
            if regions == 3 {
                break;
            }
        }
        fighters.retain(|f| !result.joining.contains(&f.id) || result.primary.contains_key(&f.id));
        // Make the preferred pair available to the local asymmetric search.
        for f in fighters {
            if let Some(c) = result.primary.get(&f.id) {
                if let Some(j) = f
                    .targets
                    .iter()
                    .position(|q| q.t.object.id == c.t.object.id)
                {
                    f.targets[..=j].rotate_right(1);
                } else {
                    f.targets.insert(0, *c);
                }
            }
        }
        result
    }

    pub(super) fn apply(
        &self,
        t: &Turn,
        fighters: &[Fighter<'a>],
        orders: &mut BTreeMap<Actor, Intent<'a>>,
        a: &mut Activity,
    ) {
        let mut directed = 0;
        let mut delayed = 0;
        for f in fighters {
            let current = orders.get(&f.id).copied().unwrap_or(f.targets[0].intent);
            if self.commit.contains(&f.id)
                && let Some(c) = self.primary.get(&f.id)
                && (matches!(current, Intent::Route(..) | Intent::Stance(..))
                    || matches!(current,Intent::Offered(o) if o["kind"]=="move"))
            {
                orders.insert(f.id, c.intent);
                directed += 1;
                continue;
            }
            let Intent::Offered(o) = current else {
                continue;
            };
            if o["kind"] != "attack" {
                continue;
            }
            let Some(target) = t.intel.by_id(text(o, "target")) else {
                continue;
            };
            if let Some(c) = self.primary.get(&f.id) {
                if building(target.object) || !f.targets.iter().any(|&x| emergency(f, x)) {
                    orders.insert(f.id, c.intent);
                    directed += 1;
                }
            } else if building(target.object) && self.hold.contains(&f.id) {
                let p = f.u.pos;
                let dir = Cell(
                    (p.0 - target.center().0).signum(),
                    (p.1 - target.center().1).signum(),
                );
                let dest = Cell(p.0 + dir.0 * 3, p.1 + dir.1 * 3);
                if t.map.atlas.inside(dest) && t.map.walk(dest) && !t.intel.knowledge.avoid(p, dest)
                {
                    orders.insert(f.id, Intent::Route(f.u, dest, false));
                    delayed += 1;
                }
            }
        }
        if directed > 0 {
            a.events.push("breach_priority")
        }
        if delayed > 0 {
            a.events.push("breach_hold")
        }
    }
    pub(super) fn preference(&self, id: Actor, e: Target) -> i32 {
        if self
            .primary
            .get(&id)
            .is_some_and(|c| c.t.object.id == e.object.id)
        {
            4200
        } else if self
            .fallback
            .get(&id)
            .is_some_and(|c| c.t.object.id == e.object.id)
        {
            1800
        } else {
            0
        }
    }
}
