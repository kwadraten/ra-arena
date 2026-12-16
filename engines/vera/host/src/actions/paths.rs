//! A path replaces the actor's previous order. Its first click goes through
//! ordinary movement (which detaches an existing plan). The remaining
//! ground clicks are staged by PlanMgr on that tick and committed once per
//! house on the next. The simulation owns all subsequent dispatches.
use super::{Cell, Checks, Command, Extensions, Kind, Order};
use crate::protocol::MAX_PATH_POINTS;
use std::collections::BTreeMap;
use vera20k_core::sim::{
    command::CommandEnvelope, intern::InternedId, world::PlanningSelectionCheck,
};

pub(crate) fn compatible(orders: &[Order]) -> bool {
    let mut next = BTreeMap::new();
    for order in orders {
        if order.kind.path() == order.waypoints.is_empty() {
            return false;
        }
        if !order.kind.path() {
            continue;
        }
        let Some(head) = order.cell() else {
            return false;
        };
        if order.waypoints.len() >= MAX_PATH_POINTS {
            return false;
        }
        for (i, &p) in order.waypoints.iter().enumerate() {
            if p == head || order.waypoints[..i].contains(&p) || p.0 > 511 || p.1 > 511 {
                return false;
            }
            // Same-frame clicks at a shared node append to *all* members.
            // Only allow a shared suffix with the same movement semantics.
            let successor = order.waypoints.get(i + 1).map(|&q| (order.kind, q));
            if let Some(previous) = next.insert(p, successor)
                && previous != successor
            {
                return false;
            }
        }
    }
    true
}

#[derive(Default)]
pub(crate) struct Batch {
    // Number of remaining legs, logical position, native click.
    edits: Vec<(usize, usize, Command)>,
}

impl Batch {
    /// None means unauthorized. Some(None) is the ordinary no-op admission
    /// for a legal march with no usable click. Never start a partial route.
    pub(crate) fn prepare(
        &mut self,
        checks: &Checks,
        ext: Extensions,
        order: &Order,
        position: usize,
    ) -> Option<Option<Command>> {
        if !ext.native_paths
            || !ext.strategic_movement
            || !order.kind.path()
            || order.product.is_some()
            || order.superweapon.is_some()
            || !compatible(std::slice::from_ref(order))
            || !checks.capability(order.subject, order.kind)
            || checks.sim.planning_selection_check(&[order.subject])
                != PlanningSelectionCheck::Admit
        {
            return None;
        }
        let kind = match order.kind {
            Kind::MarchPath => Kind::March,
            Kind::AttackMarchPath => Kind::AttackMarch,
            _ => return None,
        };
        let click = |(x, y): Cell| Order::actor(kind, order.subject, x.into(), y.into());
        let first = order.cell()?;
        if !std::iter::once(first)
            .chain(order.waypoints.iter().copied())
            .all(|p| checks.march_request(&click(p), ext))
        {
            return None;
        }
        let Some(head) = checks.validate_with(&click(first), ext) else {
            return Some(None);
        };
        let mut ready = Vec::with_capacity(order.waypoints.len());
        for (i, &p) in order.waypoints.iter().enumerate() {
            // In shroud this preserves the literal click. Do not inspect
            // hidden terrain, occupants, or future visibility here.
            let Some(command) = checks.validate_with(&click(p), ext) else {
                return Some(None);
            };
            let record =
                checks
                    .sim
                    .encode_planning_order_record(checks.owner, &command, Some(p))?;
            ready.push((
                order.waypoints.len() - i,
                position,
                Command::PlanningRecord { record },
            ));
        }
        self.edits.extend(ready);
        Some(Some(head))
    }

    pub(crate) fn stage(
        mut self,
        owner: InternedId,
        at: u64,
        commands: &mut Vec<CommandEnvelope>,
        links: &mut Links,
    ) -> bool {
        if self.edits.is_empty() {
            return false;
        }
        // Join all members of a suffix before extending its shared tail.
        // Keep player order stable within each layer.
        self.edits
            .sort_by_key(|(length, _, _)| std::cmp::Reverse(*length));
        for (_, head, command) in self.edits {
            links.0.entry(head).or_default().push(commands.len());
            commands.push(CommandEnvelope::new(owner, at, command));
        }
        true
    }
}

/// A receipt and review row correspond to one logical player request.
/// The native replay retains each admitted record independently.
#[derive(Default)]
pub(crate) struct Links(BTreeMap<usize, Vec<usize>>);
impl Links {
    pub(crate) fn complete(
        &self,
        pos: usize,
        commands: &[CommandEnvelope],
        admitted: &[CommandEnvelope],
    ) -> bool {
        self.0
            .get(&pos)
            .is_none_or(|legs| legs.iter().all(|&i| admitted.contains(&commands[i])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(actor: u64, tail: &[Cell]) -> Order {
        let mut o = Order::actor(Kind::MarchPath, actor, 10, 12);
        o.waypoints.extend_from_slice(tail);
        o
    }
    #[test]
    fn a_shared_tail_cannot_fan_out_or_extend_a_finished_route() {
        let a = path(1, &[(10, 13), (11, 15), (11, 16)]);
        assert!(compatible(&[a.clone(), path(2, &[(11, 15), (11, 16)])]));
        assert!(compatible(&[a.clone(), path(2, &[(11, 16)])]));
        assert!(!compatible(&[a.clone(), path(2, &[(10, 13), (12, 14)])]));
        assert!(!compatible(&[a.clone(), path(2, &[(11, 15)])]));
        let mut attack = path(2, &[(11, 15), (11, 16)]);
        attack.kind = Kind::AttackMarchPath;
        assert!(!compatible(&[a, attack]));
    }
    #[test]
    fn one_ordinary_lead_click_cannot_be_used_to_smuggle_a_tail() {
        let mut a = path(1, &[(11, 15)]);
        a.kind = Kind::Move;
        assert!(!compatible(&[a]));
        assert!(!compatible(&[path(2, &[])]));
        assert!(!compatible(&[path(2, &[(11, 15), (11, 16), (11, 15)])]));
        assert!(!compatible(&[path(2, &[(10, 12)])]));
        assert!(!compatible(&[path(2, &[(10, 512)])]));
    }
}
