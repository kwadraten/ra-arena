//! A pack can keep the same attack for minutes without making a dent.
//! Only the ordinary controller's uncommitted, held attacks reach this check.
use super::*;
use crate::{
    calibration::bucket,
    combat::{Activity, volley_cycle},
    execute::Dispatch,
    world::{num, text},
};
use buro_tasks::Actor;

#[cfg(test)]
mod tests;

#[derive(Eq, PartialEq)]
struct Scene {
    owner: String,
    code: String,
    at: Cell,
    health: i32,
    crew: Vec<Actor>,
    wait: u32,
}

struct Watch {
    scene: Scene,
    since: u32,
    frame: u32,
    tick: u32,
    cursor: usize,
}

#[derive(Default)]
pub(in crate::airsea) struct Salvo(Option<Watch>);

impl Scene {
    fn observe(t: &Turn, boats: &[Object], tasks: &Activity) -> Option<Self> {
        if boats.len() < 3
            || boats.len() != t.w.count(&[boats[0].code])
            || !t.book.known(boats[0].code)
        {
            return None;
        }
        // Resolve the alias anew every decision. Only an unambiguous
        // public contact can persist, never the other player's alias.
        let e = t.intel.by_id(text(boats[0].raw, "target"))?;
        let mark = e.object;
        let owner = text(mark.raw, "owner");
        let health = mark.hp?;
        if !e.enemy
            || !t.w.enemy(mark.id)
            || owner.is_empty()
            || !t.book.known(mark.code)
            || !e.stats.naval
            || e.stats.air
            || e.stats.building
            || !water(t.map, mark.pos)
            || t.w
                .targets
                .values()
                .any(|o| o.pos == mark.pos && o.id != mark.id)
            || health <= 5
        {
            return None;
        }
        let (low, high) = bucket(e.stats.full, health)?;
        let mut crew = Vec::with_capacity(boats.len());
        let mut wait = 0;
        for &u in boats {
            let id = t.ids.current(u)?;
            let rank = num(u.raw, "veterancy")?;
            if u.code != boats[0].code
                || u.hp? <= 0
                || t.ids.previous.get(&id) != Some(&(u.pos, u.hp, rank))
                || tasks.site_defense.contains_key(&id)
                || tasks.braced.contains(&id)
                || tasks.breaking_goals.contains_key(&id)
                || tasks.assignments.contains_key(&id)
                || text(u.raw, "mission") != "Attack"
                || !u.pursues(mark.id)
                || u.raw["moving"] != false
                || u.raw["targetInRange"] != true
                || u.raw["canFireAtTarget"] != false
                || !u.raw["weaponReady"].is_boolean()
                || !water(t.map, u.pos)
            {
                return None;
            }
            // A single nominal centre hit must already exceed the uncertainty
            // of the observed HP bucket. Give even the slowest boat five full
            // volleys and a full-range flight before questioning the bearing.
            let hull = t.book.profile(u);
            let hit = hull.hit(&e.stats);
            let gun = hull.selected(&e.stats)?;
            if hit.damage <= high - low || hit.reload <= 0 || !in_range(u, mark.pos, gun) {
                return None;
            }
            let delay = volley_cycle(hull, hit)
                .checked_mul(5)?
                .checked_add(gun.flight(hit.range)?)?;
            wait = wait.max(u32::try_from(delay).ok()?);
            crew.push(id);
        }
        Some(Self {
            owner: owner.to_owned(),
            code: mark.code.to_owned(),
            at: mark.pos,
            health,
            crew,
            wait,
        })
    }
}

impl Salvo {
    pub(in crate::airsea) fn review<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        boats: &[Object<'a>],
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let prior = self.0.take();
        if !t.policy.knobs.on("torpedo-stalemate") || !t.policy.knobs.on("torpedo-angles") {
            return;
        }
        let Some(scene) = Scene::observe(t, boats, tasks) else {
            return;
        };
        let frame = t.w.frame;
        let tick = t.w.tick;
        let (since, mut cursor) = prior
            .filter(|w| {
                w.scene == scene
                    && tick.checked_sub(w.tick) == Some(1)
                    && (1..=16).contains(&t.ids.elapsed)
                    && frame.checked_sub(w.frame) == Some(t.ids.elapsed)
            })
            .map_or((frame, 0), |w| (w.since, w.cursor));
        if frame - since >= scene.wait {
            // Try at most three hulls per decision. If all are pinned, keep
            // scanning next time only while the same pack is still deadlocked.
            let end = (cursor + 3).min(boats.len());
            let choice = boats[cursor..end]
                .iter()
                .copied()
                .filter(|u| u.can("march"))
                .filter_map(|u| channel::flank(t, u, scene.at).map(|p| (u, p)))
                .min_by_key(|(u, _)| (u.raw["weaponReady"] == true, t.ids.id(*u)));
            if let Some((u, p)) = choice {
                out.push((218, Intent::Route(u, p, false)));
                tasks.events.push("torpedo_shift");
            } else if end == boats.len() {
                return;
            } else {
                cursor = end;
            }
        }
        self.0 = Some(Watch {
            scene,
            since,
            frame,
            tick,
            cursor,
        });
    }

    // Any accepted command for this crew interrupts the observation.
    // A proposal lost at the order limit neither moved a boat nor broke aim.
    pub(in crate::airsea) fn submitted(&mut self, dispatch: &Dispatch) {
        if self
            .0
            .as_ref()
            .is_some_and(|w| w.scene.crew.iter().any(|id| dispatch.contains_key(id)))
        {
            self.0 = None;
        }
    }
}
