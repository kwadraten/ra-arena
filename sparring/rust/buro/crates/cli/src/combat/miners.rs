//! Empty haulers borrow a local combat slot only on confirmed oil-only maps.
//! Keep the normal economic, targeting and command arbiters authoritative.
use super::*;
use crate::{fronts::trample, investment::miner_risk_at};

pub(super) fn active(t: &Turn, f: &Fighter) -> bool {
    t.map.atlas.oil_only && t.book.has_role(f.u.code, UnitRole::Miner)
}

pub(super) fn safe(t: &Turn, u: Object, to: Cell) -> bool {
    !t.intel.knowledge.avoid(u.pos, to) && !miner_risk_at(t, u, to)
}

// Reissuing Move clears passive targeting. An unarmed chassis loses
// nothing by stepping, while a moving gun needs an uninterrupted pass.
pub(super) fn moving_gun(s: Stats) -> bool {
    [s.primary, s.secondary]
        .into_iter()
        .any(|slot| slot.base > 0 && slot.ground && s.mobile(slot, false))
}

fn exposed(u: Object, ally: &Fighter, from: Cell, h: Hit, gun: bool) -> bool {
    !ally.stats.air
        && (!gun || ally.u.hp.is_some_and(|hp| hp <= 75))
        && u.pos.d(ally.u.pos) <= 36
        && h.damage > 0
        && !h.no_auto
        && point(ally.u.pos).distance(point(from)) <= h.range + 3 * SCALE
}

pub(super) fn relief(input: &tactical::Inputs, b: &Battle, f: &Fighter) -> Option<usize> {
    let t = input.turn;
    if !["joint", "formation", "rotation", "squads"]
        .iter()
        .all(|flag| t.policy.knobs.on(flag))
    {
        return None;
    }
    input
        .slots
        .iter()
        .enumerate()
        .filter(|(k, other)| {
            !active(t, other)
                && (b.friendly..b.actors.len()).any(|j| {
                    exposed(
                        f.u,
                        other,
                        input.objects[j].pos,
                        b.hit(j, *k),
                        moving_gun(f.stats),
                    )
                })
        })
        .min_by_key(|(_, other)| (other.u.hp.unwrap_or(100), f.u.pos.d(other.u.pos)))
        .map(|(k, _)| k)
}

pub(super) fn extend<'a>(
    combat: &Combat,
    t: &Turn<'_, 'a>,
    a: &Activity,
    fighters: &mut Vec<Fighter<'a>>,
) {
    if !t.map.atlas.oil_only
        || !t.policy.knobs.on("fronts")
        || !t.policy.knobs.on("harvester-crush")
        || !t.policy.knobs.on("planning")
        || t.policy.budget.algorithm != buro_search::Algorithm::Asymmetric
    {
        return;
    }
    let reach = t.policy.knobs.get(P::CrushReachCells);
    let regular = fighters.len();
    for (&id, &u) in &t.ids.units {
        if !trample::available(t, a, id, u, false)
            || !u.can("guard")
            || a.braced.contains(&id)
            || miner_risk_at(t, u, u.pos)
        {
            continue;
        }
        let stats = t.book.profile(u);
        let cross = !combat.rests.contains_key(&id) && !combat.passes.contains_key(&id);
        let mut targets = attack(t.book, u, stats, t.w, t.intel, t.policy);
        targets.retain(|c| {
            c.h.damage > 0
                && c.t.enemy
                && t.w.enemy(c.t.object.id)
                && !c.t.stats.building
                && !c.t.stats.air
                && !c.t.stats.explodes
                && c.d <= reach * SCALE
                && ((c.h.min..=c.h.range).contains(&c.d)
                    || c.t.object.category == "infantry" && safe(t, u, c.t.center()))
        });
        if targets.is_empty() {
            // An unarmed miner can cross a soldier or relieve an exposed ally.
            // Anchor the scene to the visible threat without inventing a shot.
            let Some(&e) = t
                .intel
                .targets
                .iter()
                .filter(|e| {
                    let p = e.center();
                    e.enemy
                        && t.w.enemy(e.object.id)
                        && !e.stats.building
                        && !e.stats.air
                        && !e.stats.explodes
                        && u.pos.d(p) <= reach * reach
                        && (cross
                            && stats.definitely_crushes(&e.stats)
                            && t.map.can_cross(u.pos, p)
                            && safe(t, u, p)
                            || fighters[..regular].iter().any(|f| {
                                exposed(u, f, p, e.stats.hit(&f.stats), moving_gun(stats))
                            }))
                })
                .min_by_key(|e| u.pos.d(e.center()))
            else {
                continue;
            };
            targets.push(OptionHit {
                t: e,
                intent: Intent::Stance(u, "guard"),
                h: Hit::default(),
                score: 0,
                d: point(u.pos).distance(point(e.center())),
            });
        }
        let ready = combat
            .last
            .get(&id)
            .map_or(0, |c| c.ready.saturating_sub(t.w.frame).min(10000) as i32);
        fighters.push(Fighter {
            id,
            u,
            stats,
            targets,
            cross,
            ready,
        });
    }
}

pub(super) fn menu<'a>(
    t: &Turn<'_, 'a>,
    f: &Fighter<'a>,
    indices: &BTreeMap<&str, usize>,
    passes: &BTreeMap<Actor, Pass>,
    chosen: bool,
    relief: bool,
) -> (Menu, Bindings<'a>) {
    let mut bindings = vec![(Act::Guard, Intent::Stance(f.u, "guard"))];
    let mut fire = None;
    for c in &f.targets {
        if c.h.damage > 0
            && let Some(&j) = indices.get(c.t.object.id)
        {
            let act = Act::Pursue(j);
            fire.get_or_insert(act);
            bindings.push((act, c.intent));
        }
    }
    let mut cross = None;
    if chosen && let Some(order) = crossing(t, f, indices, passes) {
        cross = Some(order.0);
        bindings.push(order);
    }
    // Move-to-object leaves autonomous fire to the turret. Seed that pass
    // first on ties, but let the same reply search prefer a shot or a swap.
    let first = cross.or(fire).unwrap_or(Act::Guard);
    let mut scripts = [first, fire.unwrap_or(first), first, Act::Guard, first];
    let gun = moving_gun(f.stats);
    if !gun || relief {
        let mut moves = move_options(t, f);
        moves.retain(|(act, _)| {
            let Act::Move(p) = act else { return false };
            let to = Cell(p.0 / SCALE, p.1 / SCALE);
            tactical::clear(t, f.u.pos, to) && safe(t, f.u, to)
        });
        if !gun {
            let aim = point(f.targets[0].t.center());
            moves.sort_by_key(|(act, _)| match act {
                Act::Move(p) => p.distance(aim),
                _ => unreachable!(),
            });
            scripts[2] = moves.first().map_or(Act::Guard, |x| x.0);
            scripts[4] = moves.last().map_or(Act::Guard, |x| x.0);
        }
        bindings.append(&mut moves);
    }
    let menu = Menu {
        scripts,
        legal: bindings.iter().map(|x| x.0).collect(),
    };
    (menu, bindings)
}
