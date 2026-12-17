//! When a patrol covers a site, approach a safe observation point once.
//! If it remains covered, give the operative a way home instead of idling
//! in the open. Never issue an entry order on the strength of memory.
use super::*;

pub(super) struct Recall {
    pub id: Actor,
    pub leg: Option<(Cell, u32)>,
    pub last: Cell,
    pub moved: u32,
}

fn ring(t: &Turn, from: Cell, site: Cell, radii: &[i32]) -> Option<Cell> {
    let offsets = [
        (0, 1),
        (0, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (1, 1),
        (1, -1),
        (-1, -1),
    ];
    radii
        .iter()
        .flat_map(|&r| offsets.map(|(dx, dy)| Cell(site.0 + r * dx, site.1 + r * dy)))
        .filter(|&p| {
            t.map.in_playfield(p)
                && t.map.walk(p)
                && !t.map.obstruction(p)
                && !t.w.bases.iter().any(|u| u.pos == p)
                && !blocked(t, p, p)
        })
        .min_by_key(|&p| {
            (
                blocked(t, from, p),
                from.d(p).isqrt() + site.d(p).isqrt() / 2,
                p,
            )
        })
}

impl Expedition {
    pub(super) fn recall<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        let Some(r) = self.retreat.as_mut() else {
            return;
        };
        let Some(u) = t
            .ids
            .get(r.id)
            .filter(|u| t.book.has_role(u.code, UnitRole::Spy) && u.can("march"))
        else {
            self.retreat = None;
            return;
        };
        if a.riders.contains_key(&r.id) || !a.occupied.insert(r.id) {
            self.retreat = None;
            return;
        }
        let now = t.w.frame;
        let Some(shelter) =
            t.w.bases
                .iter()
                .filter(|b| b.hp != Some(0))
                .filter(|b| !blocked(t, b.pos, b.pos))
                .min_by_key(|b| (blocked(t, u.pos, b.pos), u.pos.d(b.pos), b.pos))
        else {
            return;
        };
        if u.pos.d(shelter.pos) <= 64 {
            self.retreat = None;
            a.events.push("raid_home");
            return;
        }
        if u.pos != r.last {
            r.last = u.pos;
            r.moved = now;
        }
        if let Some((way, at)) = r.leg
            && u.pos.d(way) > 1
            && (now.saturating_sub(at) < 96 || now.saturating_sub(r.moved) < 112)
            && !blocked(t, u.pos, way)
        {
            return;
        }
        let Some(p) = ring(t, u.pos, shelter.pos, &[4, 6]).and_then(|to| flank(t, u.pos, to))
        else {
            a.events.push("raid_no_exit");
            return;
        };
        self.pending = Some(Pending::Return);
        out.push((210, Intent::Route(u, p, false)));
        a.events.push("raid_return");
    }
}

impl Trip {
    pub(super) fn wait_outside<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        u: Object<'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) -> Option<Pending> {
        let now = t.w.frame;
        let dest = self.site.pos;
        if self.denied.is_none() {
            self.denied = Some(now);
            self.flank = None;
            a.events.push("raid_patrol");
        }
        if u.can("stop")
            && (self.sent.is_some()
                || self
                    .leg
                    .is_some_and(|(p, _)| p.d(dest) < 100 || blocked(t, u.pos, p)))
        {
            out.push((239, Intent::Stance(u, "stop")));
            return Some(Pending::Halt(format!("r:{}:stop:{}", t.w.tick, u.id)));
        }
        if !u.can("march")
            || self
                .leg
                .is_some_and(|(p, at)| u.pos != p && (now - self.progress < 96 || now - at < 96))
        {
            return None;
        }
        // A dog near the doorway can leave before a distant spy gets there.
        // Never close the last stretch while the detector is known.
        if u.pos.d(dest) <= 20 * 20 && !blocked(t, u.pos, u.pos) {
            return None;
        }
        let way = ring(t, u.pos, dest, &[12, 16]).and_then(|p| flank(t, u.pos, p))?;
        if u.pos.d(way) > 1 {
            out.push((199, Intent::Route(u, way, false)));
            a.events.push("raid_stage");
            return Some(Pending::Route);
        }
        None
    }
}
