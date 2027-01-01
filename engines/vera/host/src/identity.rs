//! Per-seat, one-interval history. Never match by location, type or public contacts.
use crate::{
    actions::Checks,
    view::{BYTE_CAP, View, WIRE_MAX},
};
use std::{collections::HashSet, fmt::Write};

#[cfg(not(vera_adaptive))]
#[derive(Clone)]
struct Job {
    id: u64,
    start: u64,
    lane: vera20k_core::sim::production::ProductionCategory,
    ty: vera20k_core::sim::intern::InternedId,
    order: u64,
    entity: Option<u64>,
    end: Option<(&'static str, u64)>,
}

#[derive(Clone, Default)]
pub(crate) struct History {
    #[cfg(not(vera_adaptive))]
    jobs: Vec<Job>,
    #[cfg(not(vera_adaptive))]
    next_job: u64,
    previous: HashSet<u64>,
    changes: Vec<(u64, u64, u64, &'static str)>,
}

impl History {
    #[cfg(not(vera_adaptive))]
    pub fn record(&mut self, frame: u64, change: vera20k_core::sim::world::ArenaChange) {
        use vera20k_core::sim::world::ArenaChange::*;
        let (from, to, kind) = match change {
            Transform { from, to, deploy } => {
                (from, to, if deploy { "deploy" } else { "undeploy" })
            }
            Ordered {
                order,
                lane,
                ty,
                entity,
            } => {
                self.next_job += 1;
                self.jobs.push(Job {
                    id: self.next_job,
                    start: frame,
                    lane,
                    ty,
                    order,
                    entity,
                    end: None,
                });
                return;
            }
            Promoted { order, entity } => {
                if let Some(job) = self
                    .jobs
                    .iter_mut()
                    .find(|j| j.order == order && j.end.is_none())
                {
                    job.entity = Some(entity);
                }
                return;
            }
            Delivered { held, product } => {
                if let Some(job) = self
                    .jobs
                    .iter_mut()
                    .find(|j| j.entity == Some(held) && j.end.is_none())
                {
                    job.end = Some((
                        if crate::actions::is_building(job.lane) {
                            "placed"
                        } else {
                            "released"
                        },
                        product,
                    ));
                }
                return;
            }
            Cancelled { queued, key } => {
                if let Some(job) = self.jobs.iter_mut().find(|j| {
                    j.end.is_none()
                        && if queued {
                            j.order == key
                        } else {
                            j.entity == Some(key)
                        }
                }) {
                    job.end = Some(("cancelled", 0));
                }
                return;
            }
            Lost(id) => (id, 0, "lost"),
            Gained(id) => (0, id, "gained"),
            Sold(id) => (id, 0, "sold"),
            Destroyed(id) => (id, 0, "destroyed"),
        };
        if (from == 0 || self.previous.contains(&from)) && to <= WIRE_MAX {
            self.changes.push((frame, from, to, kind));
        }
    }

    pub fn append(&mut self, checks: &Checks<'_>, view: &mut View<'_>) {
        self.previous.clear();
        self.previous.extend(view.own.iter().map(|o| o.id));
        // Optional rows never displace actions, terrain deltas or own objects.
        // The final marker commits the entire batch, including an empty one.
        let start = view.tsv.len();
        let mut sent = HashSet::new();
        let mut ended = HashSet::new();
        let mut linked = HashSet::new();
        let mut gap = false;
        for (frame, from, to, kind) in self.changes.drain(..) {
            if from != 0 && self.previous.contains(&from) {
                continue;
            }
            let (to, kind) = if to != 0 && !self.previous.contains(&to) {
                if from == 0 {
                    continue;
                }
                (0, "lost")
            } else {
                (to, kind)
            };
            if sent.insert((from, to)) {
                if (from != 0 && !ended.insert(from)) || (to != 0 && !linked.insert(to)) {
                    gap = true;
                    continue;
                }
                writeln!(view.tsv, "Z\t{frame}\t{from}\t{to}\t{kind}").unwrap();
            }
        }
        #[cfg(not(vera_adaptive))]
        for building in view.own.iter().filter(|o| o.category == "building") {
            let Some(e) = checks.sim.entities().get(building.id) else {
                continue;
            };
            let role = e.passenger_role();
            let Some(ty) = vera20k_core::sim::world::entity_object_type(
                checks.sim.interner(),
                e,
                checks.rules,
            ) else {
                continue;
            };
            let (tag, ids) = if ty.infantry_absorb {
                let Some(hold) = role.cargo() else { continue };
                ("B", hold.passengers())
            } else if ty.can_be_occupied && !role.occupants().is_empty() {
                ("G", role.occupants().ids())
            } else {
                continue;
            };
            if !ids.iter().all(|&id| {
                (1..=WIRE_MAX).contains(&id)
                    && !self.previous.contains(&id)
                    && checks
                        .sim
                        .entities()
                        .get(id)
                        .is_some_and(|p| p.owner() == checks.owner)
            }) {
                continue;
            }
            write!(view.tsv, "{tag}\t{}", building.id).unwrap();
            for id in ids {
                write!(view.tsv, "\t{id}").unwrap();
            }
            view.tsv.push('\n');
        }
        #[cfg(not(vera_adaptive))]
        {
            use crate::actions::{LANES, factory, lane_name};
            let queued: HashSet<_> = LANES
                .into_iter()
                .filter_map(|lane| factory(checks.sim, checks.owner, lane))
                .flat_map(|f| f.queue.iter().map(|q| q.enqueue_order))
                .collect();
            gap |= self.jobs.len() > 8192;
            self.jobs.retain(|job| {
                let (state, product) = job.end.unwrap_or_else(|| {
                    let state = match job.entity {
                        None if queued.contains(&job.order) => "queued",
                        Some(id) => factory(checks.sim, checks.owner, job.lane)
                            .filter(|f| f.object.and_then(|o| o.entity_id) == Some(id))
                            .map_or("interrupted", |f| {
                                if f.complete_object().is_some() {
                                    "ready"
                                } else if f.suspended || f.on_hold {
                                    "paused"
                                } else {
                                    "building"
                                }
                            }),
                        _ => "interrupted",
                    };
                    (state, 0)
                });
                let product = if self.previous.contains(&product) {
                    product
                } else {
                    0
                };
                let code = checks.sim.resolve(job.ty);
                if !crate::view::type_token(code) {
                    gap = true;
                }
                if !gap {
                    writeln!(
                        view.tsv,
                        "K\t{}\t{}\t{}\t{code}\t{state}\t{product}",
                        job.id,
                        job.start,
                        lane_name(job.lane)
                    )
                    .unwrap();
                }
                job.end.is_none() && state != "interrupted"
            });
        }
        view.tsv.push_str("Z\n");
        if gap || view.tsv.len() > BYTE_CAP {
            view.tsv.truncate(start);
        }
    }
}
