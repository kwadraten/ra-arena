//! An independently cleared air group may support the current ground
//! assault. It cannot recruit a tank, change a ground target or open a gate.
use super::*;
use crate::{fronts::ARRIVAL_WINDOW, operations::contact_time};

/// Give a delayed column no longer than the campaign's stall interval.
/// Expiring releases the air reserve without ordering it into the guns.
const WAIT: u32 = 640;

#[derive(Default)]
pub(super) struct Meeting {
    post: Option<(Cell, String, u32)>,
    joining: BTreeSet<Actor>,
}

impl Meeting {
    pub(super) fn joins(&self, id: Actor) -> bool {
        self.joining.contains(&id)
    }

    pub(super) fn same_front(&self, e: Target) -> bool {
        self.post.as_ref().is_some_and(|(goal, owner, _)| {
            e.enemy
                && e.acceptable_blast()
                && e.stats.building
                && text(e.object.raw, "owner") == owner
                && e.center().d(*goal) <= 18 * 18
        })
    }
}

/// The campaign can recall the ground column between two receipts from
/// the same sortie. The existing exchange of bases has its own mandate.
pub(super) fn recalling(t: &Turn) -> bool {
    let d = &t.intel.directive;
    t.policy.knobs.on("campaign-follow")
        && t.policy.knobs.on("siege-shift")
        && !d.trade.active()
        && (d.operation.recall || d.operation.rush_defense.is_some())
}

impl AirSea {
    /// A submitted move is not proof of movement. Recheck the actual
    /// destination even while the aircraft is already returning.
    pub(super) fn recall<'a>(&self, t: &Turn<'_, 'a>, u: Object<'a>, out: &mut Plan<'a>) {
        let home = t.w.home;
        if u.destination()
            .is_some_and(|p| p.d(home) <= 81 && self.cover.homeward(t, u.pos, p))
        {
            return;
        }
        if u.pos.d(home) > 81
            && u.can("march")
            && t.map.in_playfield(home)
            && self.cover.homeward(t, u.pos, home)
        {
            out.push((168, Intent::Route(u, home, false)));
        } else if u.moving_to(home) && u.can("stop") {
            // The previously clear return has become a crossing.
            out.push((194, Intent::Stance(u, "stop")));
        } else {
            self.cover.hold(t, u, out);
        }
    }
    /// A slow bomber can move up to the existing camp while the column
    /// assembles. A faster flyer leaves later to share its contact window.
    pub(super) fn link<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let d = &t.intel.directive;
        let op = &d.operation;
        let now = t.w.frame;
        let link = &mut self.meeting;
        link.joining.clear();
        let Some((goal, owner)) = op.funded_goal().zip(op.target_owner()).filter(|_| {
            t.policy.knobs.on("campaign-follow")
                && t.policy.knobs.on("siege-shift")
                && d.attack()
                && !d.trade.active()
                && !op.heavy_losses()
                && t.w.limit > 0
                && t.w.view["exploredTerrain"].is_array()
        }) else {
            link.post = None;
            return;
        };
        if link
            .post
            .as_ref()
            .is_some_and(|(old, name, _)| old.d(goal) > 18 * 18 || name != owner)
        {
            link.post = None;
        }
        if t.intel
            .targets
            .iter()
            .any(|&e| crate::combat::screening::local_field(t, e))
        {
            return;
        }
        for (&id, &u) in &t.ids.units {
            if !AIR_RAID.contains(&u.code)
                || busy(id, u, tasks, out)
                || self.cool.contains_key(&id)
                || !matches!(u.hp, Some(50..=100))
                || !u.can("march")
                || u.raw["targetInRange"] == true
                || !crate::operations::is_ours(t, u)
            {
                continue;
            }
            let s = t.book.profile(u);
            if role(u, s) != Some(Role::Air)
                || !s.armed_on_ground()
                || s.aircraft
                || s.ammo > 0
                || u.raw["reloading"] == true
                || threatened(t, u.pos, u.pos)
            {
                continue;
            }
            let (site, _, since) = link
                .post
                .get_or_insert_with(|| (goal, owner.to_owned(), now));
            *site = goal;
            let eta = contact_time(u.pos, goal, &s);
            if op.advancing
                && op
                    .column_eta
                    .is_some_and(|frames| eta.saturating_add(ARRIVAL_WINDOW) >= frames)
            {
                link.joining.insert(id);
                tasks.events.push("air_column_join");
                continue;
            }
            if now.saturating_sub(*since) >= WAIT {
                continue;
            }
            // Stay on the near side. A stale air order may still be
            // moving into the fight, so silence alone is not a hold.
            let stage = op.staging.filter(|&p| {
                op.contact_at(goal)
                    .is_some_and(|clock| eta > clock.saturating_add(ARRIVAL_WINDOW))
                    && p.d(goal) < u.pos.d(goal)
                    && p.d(goal) >= 23 * 23
                    && t.map.atlas.inside(p)
                    && t.map.in_playfield(p)
                    && !threatened(t, u.pos, p)
                    && !self.cover.memory(t, u.pos, p)
            });
            if let Some(site) = stage {
                if !u.moving_to(site) {
                    out.push((168, Intent::Route(u, site, false)));
                }
                tasks.events.push("air_column_stage");
            } else {
                if u.raw["moving"] == true {
                    if !u.can("stop") {
                        continue;
                    }
                    out.push((168, Intent::Stance(u, "stop")));
                }
                tasks.events.push("air_column_wait");
            }
            tasks.occupied.insert(id);
        }
    }
}
