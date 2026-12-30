//! Compare observed forces through their effective fire against a reference
//! chassis. Unknown, reversible, unarmed and air-only units cannot satisfy
//! the assault gate simply by inflating the number of owned vehicles.
use super::*;
use crate::ballistics;
use buro_strategy::lanchester::{ForceEntry, OPENING_FRAMES};
mod relief;

pub(super) fn reference(t: &Turn) -> Option<Stats> {
    let canonical = crate::knowledge::FACTION_TANKS;
    let family = (0..3).max_by_key(|&i| {
        t.w.count(&[FACTORY[i]]) * 2 + t.w.count(&[YARD[i]]) + t.w.count(&[canonical[i]])
    });
    family
        .map(|i| canonical[i])
        .into_iter()
        .chain(TANK.iter().copied().filter(|c| t.w.count(&[c]) > 0))
        .map(|c| t.book.get(c, "vehicle", 0, None))
        .find(|s| {
            s.cost_known
                && s.body_known
                && s.speed > 0
                && (100..=50000).contains(&s.price)
                && s.hit(s).damage > 0
        })
}
pub(crate) fn is_ours(t: &Turn, u: Object) -> bool {
    let borrowed = &t.intel.knowledge.links.reversible_cells;
    (!t.policy.knobs.on("factory-exit") || !t.ids.unloading.contains(u.id))
        && (borrowed.is_empty() || !borrowed.contains(&(u.pos, u.code.to_owned())))
        && crate::combat::combatant(t.book, u.code)
        && t.book.yard_for(u.code).is_none()
}
fn output(s: Stats, d: Stats) -> i64 {
    let h = s.hit(&d);
    if h.damage <= 0 || h.reload <= 0 {
        return 0;
    }
    // Sustained resistance, not the first volley used in local combat.
    // Ignore flight time so a nearby field remains a conservative estimate.
    (i64::from(h.damage) * i64::from(h.burst.max(1)) * 100 / i64::from(h.reload.max(s.pad_cycle)))
        .clamp(1, 10000)
}
pub(crate) fn against(s: Stats, unit: Stats, hp: i32) -> i32 {
    let health = i64::from(hp.clamp(0, 100));
    if !s.body_known || health == 0 {
        return 0;
    }
    let reference = i64::from(price(unit).clamp(100, 50000));
    let fire = output(s, unit);
    if fire == 0 {
        let special = if s.can_control(&unit) {
            reference * i64::from(s.control_slots.min(3))
        } else if s.can_parasite(&unit) {
            reference * 2 / 3
        } else if s.channel(&unit).is_some() {
            reference / 2
        } else {
            0
        };
        return (special.min(10000) * health / 100) as i32;
    }
    // Capability relative to the reference chassis: geometric mean of
    // anti-reference fire and durability, independent of the unit's price.
    let index = fire * i64::from(s.full.clamp(1, 20000)) * 10000
        / (output(unit, unit).max(1) * i64::from(unit.full.max(1)));
    let weight = (reference * index.isqrt() / 100).clamp(1, reference * 4);
    (weight * health / 100).min(10000) as i32
}
pub(crate) fn power(u: Object, s: Stats, unit: Stats) -> i32 {
    if s.speed <= 0
        || s.naval && !s.amphibious
        || s.building
        || s.spy
        || s.engineer
        || !u.can("march")
        || text(u.raw, "mode") == "repair"
        || !s.cost_known
        || u.hp.is_some_and(|v| v < 30)
    {
        return 0;
    }
    let health = i64::from(u.hp.unwrap_or(100).clamp(0, 100));
    if (s.primary.spawner || s.secondary.spawner) && s.body_known {
        let cost = i64::from(price(s).min(6500));
        return (cost * 3 / 4 * health / 100).min(10000) as i32;
    }
    against(s, unit, u.hp.unwrap_or(100))
}

#[derive(Clone)]
pub(super) struct Sighting<'a> {
    pub name: &'a str,
    pub owner: &'a str,
    pub pos: Cell,
    pub stats: Stats,
    pub fixed: bool,
    pub quality: i32,
    pub hp: i32,
    pub seen: bool,
    pub radius: i32,
    /// Marginal capability loss assessed upstream on this live structure.
    /// A remembered position can inform risk but cannot trigger a sortie.
    pub denial: i32,
    heading: Cell,
    value: i32,
    objective: Option<i32>,
}
impl Sighting<'_> {
    pub fn force(&self) -> i32 {
        self.value
    }
}
pub(super) fn scan<'a>(t: &'a Turn, tank: Stats) -> Vec<Sighting<'a>> {
    let mut foes = Vec::with_capacity(t.intel.knowledge.contacts.len().min(512));
    let visible = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && building(e.object))
        .map(|e| {
            (
                (text(e.object.raw, "owner"), e.center()),
                (e.priority().clamp(0, 10000), e.denial_value(t.book)),
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut add = |name, owner, pos, stats: Stats, fixed, quality: i32, hp, seen, heading| {
        let q = quality.clamp(0, 100);
        if q < 10 {
            return;
        }
        let mut strength = against(stats, tank, hp);
        if stats.engineer || stats.demolition || stats.spy {
            strength = strength.max(350);
        }
        let radius = (stats.primary.range.max(stats.secondary.range) / SCALE).clamp(3, 24);
        let asset = visible.get(&(owner, pos)).copied();
        foes.push(Sighting {
            name,
            owner,
            pos,
            stats,
            fixed,
            quality: q,
            hp,
            seen,
            radius,
            heading,
            value: strength * q / 100,
            objective: asset.map(|x| x.0),
            denial: asset.map_or(0, |x| x.1),
        });
    };
    if t.intel.knowledge.contacts.is_empty() {
        for e in t.intel.targets.iter().filter(|e| e.enemy).take(512) {
            let o = e.object;
            add(
                o.code,
                text(o.raw, "owner"),
                e.center(),
                e.stats,
                e.stats.building || building(o),
                100,
                o.hp.unwrap_or(100),
                true,
                Cell(0, 0),
            );
        }
    } else {
        for e in t.intel.knowledge.contacts.iter().take(512) {
            let stats = t.book.get(&e.code, &e.category, 0, None);
            add(
                &e.code,
                &e.owner,
                e.cell,
                stats,
                e.fixed,
                e.quality,
                e.health,
                e.seen == t.w.frame,
                if e.seen == t.w.frame {
                    e.heading()
                } else {
                    Cell(0, 0)
                },
            );
        }
    }
    foes
}

#[derive(Default, Debug, Clone)]
pub(super) struct Relief {
    pub local: i32,
    pub reinforce: i32,
    pub memory: i32,
    pub cut_off: i32,
    pub other_front: i32,
}

#[derive(Default, Debug, Clone)]
pub(super) struct Enemy {
    pub relief: Relief,
    pub goal: Option<Cell>,
    /// Authorized strength unable to engage this particular site.
    pub stranded_power: i32,
    /// Reference tank frames for this site alone. Zero means no measured shot.
    pub objective_work: i32,
    pub owner: String,
    pub value: i32,
    pub count: usize,
    pub recent: bool,
    pub open: bool,
    pub coverage: i32,
    pub persistence: i32,
    pub input: Stronghold,
    pub prediction: buro_strategy::lanchester::BattlePrediction,
    pub capital: Option<Cell>,
    pub alternatives: usize,
    pub capital_requirement: usize,
}
pub(super) fn objective<'a>(
    t: &Turn,
    foes: &'a [Sighting],
    last: Option<history::Focus<'_>>,
) -> Option<&'a Sighting<'a>> {
    let fallback = t.intel.directive.objective;
    foes.iter()
        .filter(|e| e.fixed && !e.stats.naval && e.quality >= 25 && e.pos.d(t.w.home) > 100)
        .max_by_key(|e| {
            let local = i32::from(last.is_some_and(|prior| prior.matches(e))) * 12000;
            let kind = t.book.kind(e.name);
            let tech = t.policy.knobs.on("technology")
                && t.intel.knowledge.tech_threat(
                    e.owner,
                    t.w.frame,
                    t.policy
                        .knobs
                        .get(crate::params::P::TechnologyPredictionHorizon)
                        .max(0) as u32,
                    t.policy
                        .knobs
                        .get(crate::params::P::TechnologyThreatBeliefBps)
                        .clamp(0, 10000) as u32,
                );
            let base = if t.policy.knobs.on("technology")
                && let Some(v) = e.objective
            {
                v
            } else if SUPER.contains(&e.name)
                && !matches!(kind, Kind::ConYard | Kind::Factory | Kind::Refinery)
            {
                crate::knowledge::OBJECTIVE_SUPER
            } else {
                crate::knowledge::objective_value(kind, t.policy.knobs.on("technology"))
            };
            let tech_bonus = if tech
                && e.objective.unwrap_or(0) > crate::strategic::price(e.stats)
                && matches!(kind, Kind::Lab | Kind::Superweapon)
                && t.book.level_access(e.name) == Some(true)
            {
                t.policy
                    .knobs
                    .get(crate::params::P::OperationsTechTargetBonus)
                    .max(0)
            } else {
                0
            };
            // Prefer the current sector over an isolated contact on the
            // way there. All neighbours share this bonus, so it cannot
            // impose a construction-yard preference within the sector.
            let active = i32::from(fallback.is_some_and(|p| p.d(e.pos) <= 256))
                * if t.policy.knobs.on("technology") {
                    1300
                } else {
                    700
                };
            (
                base * e.quality / 100 + tech_bonus + local + active
                    - e.pos.d(t.w.home).isqrt() * 14,
                Reverse(e.pos),
            )
        })
}

/// Earliest contact in frames. A support unit without a ground weapon must
/// cover the full distance. Do not give it reach from an air-only launcher.
pub(crate) fn contact_time(at: Cell, goal: Cell, s: &Stats) -> i32 {
    ground_contact(point(at).distance(point(goal)), s)
}
fn ground_contact(distance: i32, s: &Stats) -> i32 {
    // Prefer the firing band of direct guns. Only specialists without one
    // should time their arrival by a control or other support weapon.
    let speed = s.cruise().unwrap_or(s.speed);
    let enter = |w: &crate::rules::Slot| ballistics::closing(distance, w.min, w.range, speed);
    let mut guns = s.guns(false).peekable();
    let band = if guns.peek().is_some() {
        guns.filter_map(enter).min()
    } else {
        s.weapons(false).filter_map(enter).min()
    };
    band.or_else(|| ballistics::closing(distance, 0, 0, speed))
        .unwrap_or(1_000_000)
}

/// The caller supplies only the current authorized formation. An arrival
/// offsets the start of this engagement, never a distance on the map.
pub(crate) fn attackers<'a, 'b>(
    members: impl Iterator<Item = (Object<'a>, &'b Stats)>,
    goal: Cell,
    start: i32,
    horizon: i32,
) -> Vec<ForceEntry> {
    members
        .filter(|(_, s)| s.body_known)
        .take(48)
        .map(|(u, s)| {
            let distance = point(u.pos).distance(point(goal));
            let profile = s.lanchester_profile(0);
            let arrival = ground_contact(distance, s);
            // The first shot and arrival are both relative to battle start.
            // The rank can take damage while waiting to shoot.
            let opening_delay = if profile.can_hit_ground {
                ballistics::ground_opening(u, s, distance).map_or(OPENING_FRAMES, |f| {
                    (f - start).clamp(0, OPENING_FRAMES as i32) as u32
                })
            } else {
                0
            };
            ForceEntry {
                profile,
                count_hundredths: 100,
                arrival_frame: (arrival - start).clamp(0, horizon) as u32,
                opening_delay,
                hp_pct: u.hp.unwrap_or(100).clamp(1, 100),
            }
        })
        .collect()
}

pub(super) fn estimate(
    t: &Turn,
    foes: &[Sighting],
    tank: Stats,
    target: Option<&Sighting>,
    approach: i32,
    survey: Option<&Survey>,
    army: &[(Object, Stats)],
) -> Enemy {
    let goal = target
        .map(|e| e.pos)
        .or(t.intel.directive.objective)
        .or(t.map.atlas.opposite)
        .filter(|p| t.map.atlas.inside(*p) && p.d(t.w.home) > 100);
    let Some(center) = goal else {
        return Enemy::default();
    };
    let mut result = Enemy {
        goal,
        owner: target.map_or_else(String::new, |e| e.owner.to_owned()),
        open: true,
        ..Default::default()
    };
    let mut siege = Stronghold {
        reference: tank.price,
        travel: approach.max(0),
        known: target.is_some(),
        ..Default::default()
    };
    let guard = |p: Cell| p.d(center).isqrt();
    let mut high_value = false;
    let mut structures = 0;
    let mut age_base = 0;
    let window = relief::Window {
        survey,
        tank,
        center,
        owner: &result.owner,
        arrival: approach,
    };
    let mut delivery = None::<i32>;
    for e in foes {
        let d = guard(e.pos);
        if e.fixed {
            if e.owner == result.owner
                && let Some(delay) = window.delivery(t, e)
            {
                delivery = Some(delivery.map_or(delay, |x| x.min(delay)));
            }
            if d > 22 {
                continue;
            }
            // A third party can interfere but its industry is not counted as
            // belonging to the capital currently being evaluated.
            if d <= e.radius + 10 {
                siege.fixed += e.force();
            }
            if e.owner != result.owner {
                continue;
            }
            if e.quality >= 40 {
                result.count += 1;
                result.value +=
                    crate::valuation::strength(e.stats, e.quality.clamp(1, 100)).min(5000);
                result.recent |= e.seen;
                high_value |= matches!(
                    t.book.kind(e.name),
                    Kind::ConYard | Kind::Factory | Kind::Barracks
                ) || e.stats.counts_as_building();
                if !e.seen {
                    age_base += crate::valuation::strength(e.stats, 100).min(3000)
                        * (100 - e.quality)
                        / 100;
                }
                let damage = output(tank, e.stats);
                if damage > 0 {
                    let hp = i64::from(e.stats.full.clamp(1, 100000))
                        * i64::from(e.hp.clamp(1, 100))
                        / 100;
                    let frames = (hp * 100 / damage).clamp(1, 10000) as i32;
                    siege.work += frames;
                    if e.stats.body_known && target.is_some_and(|site| std::ptr::eq(site, e)) {
                        result.objective_work = frames;
                    }
                    structures += 1;
                } else if e.stats.counts_as_building() {
                    result.open = false;
                }
            }
        } else {
            siege.mobile += window.credit(t, e, &mut result.relief);
        }
    }
    siege.delivery = delivery.unwrap_or(0);
    if let Some(p) = t.intel.knowledge.enemies.get(&result.owner) {
        // p.field already contains the observed contacts in purchase
        // credits. A unit with poor anti-armor output is not evidence for
        // buying an additional hidden defender.
        let posterior = t.policy.knobs.on("bayesian-intel") && !p.belief.hypotheses.is_empty();
        let hidden = p.hidden_estimate();
        siege.hidden = if posterior {
            hidden.clamp(0, i64::from(tank.price) * 6) as i32
        } else {
            (hidden.max(0) / 4).min(i64::from(tank.price) * 4) as i32
        };
        siege.output900 = p.capacity900_estimate().clamp(0, 50000) as i32;
    }
    siege.hidden += (age_base / 4).min(tank.price * 2);
    result.coverage = t.map.recent_coverage(center, t.w.frame);
    if siege.known {
        let unseen = (16 - result.coverage).max(0);
        let unknown = if result.count < 4 { 4 } else { 2 };
        siege.hidden = siege.hidden.max(tank.price * unseen * unknown / 16);
    }
    siege.fixed = siege.fixed.min(300000);
    siege.mobile = siege.mobile.min(300000);
    siege.work = siege.work.min(500000);
    // A stale record can justify staging, not a blind assault into an empty
    // area verified in the meantime.
    result.open &= structures > 0
        && (high_value || target.is_some_and(|e| e.seen))
        && (result.recent || !t.map.visible(center));
    result.input = siege;
    if t.policy.knobs.on("lanchester-power") {
        use buro_strategy::lanchester::{EngagementContext, evaluate};
        // Apply reachability before the cap. An isolated rank must not
        // displace a local one in the simulation.
        let own_entries = attackers(
            army.iter()
                .filter(|(u, s)| super::approach::can_engage(t, survey, u.pos, s, center))
                .map(|(u, s)| (*u, s)),
            center,
            approach,
            1800,
        );
        let mut enemy_entries = Vec::new();
        for (idx, e) in foes
            .iter()
            .filter(|e| {
                e.stats.body_known
                    && e.pos.d(center) <= 625
                    && (e.fixed || window.earliest(t, e).is_some())
            })
            .take(48)
            .enumerate()
        {
            enemy_entries.push(ForceEntry {
                profile: e.stats.lanchester_profile((idx + 1) as u16),
                count_hundredths: e.quality.clamp(10, 100),
                arrival_frame: 0,
                opening_delay: 0,
                hp_pct: e.hp.clamp(1, 100),
            });
        }
        if siege.hidden > 0 && tank.body_known && tank.price > 0 {
            let reserve_count = (siege.hidden * 100 / tank.price.max(100)).clamp(50, 800);
            enemy_entries.push(ForceEntry {
                profile: tank.lanchester_profile(999),
                count_hundredths: reserve_count,
                arrival_frame: 240,
                opening_delay: 0,
                hp_pct: 100,
            });
        }
        let ctx = EngagementContext {
            chokepoint_width: if result.alternatives <= 1 { 4 } else { 12 },
            ..Default::default()
        };
        let pred = evaluate(&own_entries, &enemy_entries, &ctx);
        let own_val: i64 = own_entries
            .iter()
            .map(|e| i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths.max(0)) / 100)
            .sum();
        let enemy_val: i64 = enemy_entries
            .iter()
            .map(|e| i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths.max(0)) / 100)
            .sum();
        crate::learn::record_lanchester("operations_forces", &pred, own_val, enemy_val);
        result.prediction = pred;
    }
    result
}
