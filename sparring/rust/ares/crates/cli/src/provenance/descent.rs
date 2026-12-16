//! The public view can list a parachutist long before it can act. Count
//! stationary arrivals at each landing cell without assuming persistent IDs.
use super::*;
use crate::combat::Activity;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct DropStatus {
    pub falling: BTreeSet<Actor>,
    pub landed: BTreeMap<Actor, Cell>,
}

impl DropStatus {
    pub fn diagnostic(&self) -> serde_json::Value {
        serde_json::json!({"falling":self.falling.iter().map(|a|a.0).collect::<Vec<_>>(),
            "landed":self.landed.iter().map(|(a,p)|(a.0,p.0,p.1)).collect::<Vec<_>>()})
    }
}

#[derive(Default)]
pub struct Descent {
    last: Option<u32>,
    stationary: BTreeMap<(&'static str, Cell), Stack>,
    flight: Option<(Cell, u32, usize)>,
    ground: BTreeMap<Actor, (Cell, u32)>,
}
struct Stack {
    since: u32,
    count: usize,
    deployment: Option<(Cell, u32)>,
}

impl Descent {
    pub fn observe(
        &mut self,
        t: &Turn,
        flight: Option<(Cell, u32, u32, &'static str)>,
        seats: Option<usize>,
        a: &mut Activity,
    ) {
        let now = t.w.frame;
        let fresh = self.last.is_none_or(|n| now <= n || now - n > 32);
        if fresh {
            *self = Self::default();
        }
        self.last = Some(now);
        let delay = t.book.support.descent().min(2400);
        let mut cells = BTreeMap::<_, Vec<_>>::new();
        for (&id, &u) in t.ids.units.iter().take(512) {
            let code = match u.code {
                "E1" => "E1",
                "E2" => "E2",
                "INIT" => "INIT",
                _ => continue,
            };
            if u.category == "infantry" {
                cells.entry((code, u.pos)).or_default().push((id, u));
            }
        }
        self.ground.retain(|&id, (p, end)| {
            now < *end && t.ids.get(id).is_some_and(|u| u.pos.d(*p) <= 400)
        });
        self.stationary.retain(|key, _| cells.contains_key(key));
        for (&key, rows) in &cells {
            let moved = rows
                .iter()
                .any(|(id, u)| t.ids.previous.get(id).is_some_and(|v| v.0 != u.pos));
            let slot = self.stationary.entry(key).or_insert(Stack {
                since: now,
                count: 0,
                deployment: None,
            });
            // Never immobilize a platoon already present at the drop zone.
            // When stacks mix, retaining control of the old soldiers wins.
            if fresh || moved || slot.count > rows.len() {
                slot.since = 0;
                slot.deployment = None;
            }
            if let Some((p, lo, hi, code)) = flight
                && (lo..=hi).contains(&now)
                && key.0 == code
                && key.1.d(p) <= 64
                && slot.since != 0
                && slot.since >= lo
                && seats.is_some_and(|n| (2..=24).contains(&n))
            {
                if self.flight.is_none_or(|x| (x.0, x.1) != (p, lo)) {
                    self.flight = Some((p, lo, 0));
                }
                let used = &mut self.flight.as_mut().unwrap().2;
                let extra = if slot.deployment.is_none() {
                    rows.len()
                } else {
                    rows.len().saturating_sub(slot.count)
                };
                if *used + extra <= seats.unwrap_or(0) {
                    *used += extra;
                    let until = slot.since.saturating_add(delay.saturating_sub(15));
                    slot.deployment = Some((p, until));
                } else {
                    slot.deployment = None;
                    slot.since = 0;
                }
            } else if slot.count < rows.len() && slot.deployment.is_some() {
                slot.deployment = None;
                slot.since = 0;
            }
            slot.count = rows.len();
            let Some((center, release)) = slot.deployment else {
                continue;
            };
            for &(id, u) in rows {
                let actionable = t.w.actions(u).any(|o| {
                    matches!(text(o, "kind"), "attack" | "force_attack")
                        && t.w.enemy(text(o, "target"))
                });
                if now >= release || actionable {
                    if self
                        .ground
                        .insert(id, (center, release.saturating_add(384)))
                        .is_none()
                    {
                        a.events.push(if actionable {
                            "drop_attack_ready"
                        } else {
                            "drop_release_estimate"
                        });
                    }
                } else if !self.ground.contains_key(&id) {
                    a.drops.falling.insert(id);
                    a.occupied.insert(id);
                }
            }
            if now >= release {
                slot.deployment = None;
                slot.since = 0;
            }
        }
        if !a.drops.falling.is_empty() {
            a.events.push("drop_descending");
        }
        a.drops
            .landed
            .extend(self.ground.iter().map(|(&id, &(p, _))| (id, p)));
    }
}
