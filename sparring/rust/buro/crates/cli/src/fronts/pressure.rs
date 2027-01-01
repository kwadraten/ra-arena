//! A second gun can change the exchange against an isolated worker.
//! The sortie owns both seats. A short receipt may restrict who finishes
//! a damaged worker. Never retain a turn-local action or alias.
use super::*;
use crate::ballistics;
use buro_strategy::race::{HORIZON, Salvo, first_breach};

mod receipt;
pub(super) use receipt::{Receipt, accepted};
pub(super) const REMAINDER: i32 = 350;
const STEP: i32 = 16;

struct Window {
    gun: Salvo,
    deadline: u32,
}

fn window(t: &Turn, m: &Member, enemy: Target, goal: Cell) -> Option<Window> {
    let gain = m.s.speed - enemy.stats.speed;
    let slot = m.s.selected(&enemy.stats)?;
    let counter = enemy.stats.selected(&m.s)?;
    if gain <= 0
        || !m.s.body_known
        || m.s.ammo >= 0
        || !slot.conventional_damage()
        || slot.inaccurate
        || !counter.conventional_damage()
    {
        return None;
    }
    let hit = m.s.hit(&enemy.stats);
    let back = enemy.stats.hit(&m.s);
    let dist = point(m.u.pos).distance(point(goal));
    let travel = ballistics::closing(dist, hit.min, hit.range, m.s.speed)?;
    let ready = ballistics::opening(m.u, &m.s, travel, hit.reload)?;
    let flight = slot.flight(dist.min(hit.range)).unwrap_or(STEP)
        + 4 * i32::from(hit.burst.saturating_sub(1));
    let gun = ballistics::sustained(hit, ready + ballistics::aim_delay(slot.inviso) + flight);

    // Charge all return volleys to THIS tank, starting with immediate fire
    // at the earliest possible contact. Keep one observation to react and
    // get a cell clear of a pursuing worker at relative speed.
    let current = point(m.u.pos).distance(point(enemy.center()));
    let contact = ballistics::closing(current, 0, back.range, m.s.speed + enemy.stats.speed)?;
    let escape = (back.range + SCALE - hit.range.min(dist).min(current)).max(0);
    let exit = ballistics::approach_delay(escape, gain);
    let incoming = ballistics::sustained(back, 0);
    let volleys = (m.s.hp(m.u) as u32 - 1).checked_div(incoming.damage)?;
    let fatal = (contact as u32).saturating_add(volleys.saturating_mul(incoming.reload));
    let deadline = fatal.checked_sub((STEP + exit + 1) as u32)?;
    // Rechecked every turn. Allow for the partner and the shot in flight
    // before a retreat, even when the firing point is already in reach.
    (gun.arrive <= deadline && press_route(t, m, enemy, goal, ready + flight + STEP, exit))
        .then_some(Window { gun, deadline })
}

pub(super) fn pair(
    t: &Turn,
    enemy: Target,
    ranked: &[(i32, &Member, Cell)],
    prior: Option<&Receipt>,
) -> Option<[(Actor, Cell); 2]> {
    if !enemy.stats.body_known {
        return None;
    }
    let hp = enemy.stats.hp(enemy.object);
    let (members, horizon) = if hp <= REMAINDER {
        let prior = prior?;
        (Some(prior.guns), prior.remaining(t, enemy)?)
    } else {
        (None, HORIZON)
    };
    let mut previous = Vec::<(Actor, Cell, Window)>::new();
    for &(_, m, goal) in ranked {
        // Solo-capable guns have already had their route checked. A failed
        // route cannot be cured by another gun or spend a second path check.
        if members.is_some_and(|ids| !ids.contains(&m.id)) || wins_duel(m, enemy) {
            continue;
        }
        let Some(w) = window(t, m, enemy, goal) else {
            continue;
        };
        for (id, at, other) in &previous {
            if *at != goal || *id == m.id || other.gun.arrive.abs_diff(w.gun.arrive) > STEP as u32 {
                continue;
            }
            let fire = [(other.gun, u32::MAX), (w.gun, u32::MAX)];
            let deadline = horizon.min(other.deadline).min(w.deadline);
            if first_breach(&fire, hp as u32, 0, deadline).is_some() {
                return Some([(*id, *at), (m.id, goal)]);
            }
        }
        previous.push((m.id, goal, w));
    }
    None
}
