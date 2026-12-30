//! At completion, give uncommitted bystanders one short chance to leave.
//! A move is not placement authority. Only the regular placement code may
//! accept a subsequent current offer.
use super::*;
use crate::{construction, posture};

const WAIT: u32 = 128;

fn foundation(t: &Turn, a: &Activity, work: Option<Work>) -> Option<(&'static str, Rect)> {
    if let Some(w) = work {
        return w
            .placed
            .is_none()
            .then_some((w.site.code, w.site.footprint));
    }
    let &[(code, at)] = a.extension.path.as_slice() else {
        return None;
    };
    let size = t.book.get(code, "building", 0, None).footprint;
    (a.extension.gain > 0 && geometry::shape(size)).then_some((code, Rect { at, size }))
}

impl Manager {
    pub(super) fn make_room<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        m: &Investment,
        a: &mut Activity,
        out: &mut Plan<'a>,
        work: Option<Work>,
    ) {
        self.waiting = self.waiting.filter(|_| {
            list(t.w.view, "production")
                .iter()
                .any(|q| REFINERY.contains(&text(q, "type")) && q["state"] == "ready")
        });
        let op = &t.intel.directive.operation;
        if m.imminent
            || m.selling
            || m.recovering().is_some()
            || m.destination.is_some()
            || m.bridgehead().is_some()
            || a.rear_alarm.is_some()
            || t.intel.directive.trade.active()
            || op.recall
            || op.advancing
            || op.allocation.now.assault
            || op.escort.is_some()
        {
            return;
        }
        let Some((code, r)) = foundation(t, a, work) else {
            return;
        };
        if !REFINERY.contains(&code)
            || !r.cells().all(|p| {
                safe(t, p)
                    && !t.map.obstruction(p)
                    && t.map
                        .surface(p)
                        .is_some_and(|(_, _, kind)| kind.is_some_and(|k| t.book.buildable_land(k)))
            })
            || !list(t.w.view, "production")
                .iter()
                .any(|q| q["type"] == code && q["state"] == "ready")
            || t.w
                .offers
                .iter()
                .any(|o| o["kind"] == "place" && o["type"] == code && Cell::at(o) == Some(r.at))
        {
            return;
        }
        let layout = Layout::read(t, r.at);
        let adjacent = t.book.get(code, "building", 0, None).adjacent;
        if !layout.anchors.iter().any(|p| p.ring(r, adjacent))
            || !layout.available(t, r, code, &[], false, &[])
        {
            return;
        }
        let now = t.w.frame;
        let since = self
            .waiting
            .filter(|(at, start)| *at == r.at && *start <= now)
            .map_or(now, |(_, f)| f);
        self.waiting = Some((r.at, since));
        if now - since >= WAIT {
            return;
        }
        let mut moves = Vec::new();
        let mut exits = BTreeSet::new();
        let pad = crate::knowledge::unloading_pad_stock(code, r.at);
        for (&id, &u) in &t.ids.units {
            let stats = t.book.profile(u);
            if stats.air || !construction::covers(r.at, r.size, u.pos) {
                continue;
            }
            if moves.len() >= t.w.limit.min(2)
                || posture::reserved(id, u, a, out)
                || !matches!(text(u.raw, "mission"), "Guard" | "Area_Guard" | "None")
                || !text(u.raw, "target").is_empty()
                || u.hp.is_none_or(|hp| hp < 65)
                || u.raw["moving"] == true
                || u.raw["deployed"] == true
                || u.raw["parasite"] == true
                || t.book.yard_for(u.code).is_some()
                || MINER.contains(&u.code)
                || matches!(
                    t.book.role(u.code),
                    crate::rules::Role::Miner | crate::rules::Role::Transport
                )
                || stats.seats > 0
                || t.w.loaded(u)
                || a.retiring.contains(&u.pos)
            {
                return;
            }
            let Some(exit) = construction::vacate(t, u, r.at, r.size, |p| {
                !exits.contains(&p)
                    && pad.d(p) > 2
                    && safe(t, p)
                    && t.map.walk(p)
                    && !t.map.obstruction(p)
                    && !layout.occupied.contains(&p)
                    && !layout.exits.contains(&p)
                    && t.w.ore_at(p).is_none()
                    && !t.w.units.iter().any(|o| o.pos == p)
            }) else {
                return;
            };
            exits.insert(Cell::at(exit).expect("offered move"));
            moves.push((id, exit));
        }
        if !moves.is_empty() {
            a.extension.defer = Some(code);
            for (id, order) in moves {
                a.occupied.insert(id);
                out.push((197, Intent::Offered(order)));
            }
            a.events.push("clearance_vacate");
        }
    }
}
