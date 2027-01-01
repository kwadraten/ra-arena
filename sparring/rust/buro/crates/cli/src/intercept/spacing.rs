//! Place mobile AA beside the bomber's route. The endpoint is a protected
//! district, not an assertion that the observed bomber has selected it.
use super::*;

pub(super) struct Line {
    base: Cell,
    lead: Cell,
    bomber: Cell,
    dx: i32,
    dy: i32,
    len: i32,
    margin: i32,
    reserved: Vec<Cell>,
}

pub(super) struct Place {
    pub site: Cell,
    pub dodge: bool,
}

impl Line {
    pub fn new(t: &Turn, base: Cell, screen: &Screen, signal: &Alarm, x: &Stats) -> Option<Self> {
        let lead = screen.barrier.lead?;
        if signal.seen != t.w.frame || !t.policy.knobs.on("raid-spacing") {
            return None;
        }
        let bomber = signal.approach;
        let dx = bomber.0 - base.0;
        let dy = bomber.1 - base.1;
        let len = base.d(bomber).isqrt();
        if len == 0 {
            return None;
        }
        // Leave room for rounding a unit to its cell and for the blast.
        // The extra cell also keeps fragile teams apart at impact.
        let margin = ((x.primary.range + x.primary.radius + SCALE - 1) / SCALE + 1).clamp(3, 6);
        Some(Self {
            base,
            lead,
            bomber,
            dx,
            dy,
            len,
            margin,
            reserved: Vec::new(),
        })
    }

    fn cross(&self, p: Cell) -> i32 {
        self.dx * (p.1 - self.base.1) - self.dy * (p.0 - self.base.0)
    }

    fn exposed(&self, p: Cell) -> bool {
        let along = self.dx * (p.0 - self.base.0) + self.dy * (p.1 - self.base.1);
        let radius = self.margin;
        p.d(self.bomber) <= radius * radius
            || (along >= 0
                && along <= self.base.d(self.bomber)
                && self.cross(p).abs() < radius * self.len)
    }

    pub fn assign(&mut self, t: &Turn, u: Object, r: i32) -> Option<Place> {
        if r <= self.margin || !u.can("march") {
            return None;
        }
        let side = self.cross(u.pos);
        let dodge = self.exposed(u.pos) && u.pos.d(self.bomber) <= (r + 1) * (r + 1);
        let lane = (self.margin + 1).min(r - 1);
        let anchor = if dodge { self.bomber } else { self.lead };
        let mut best = None;
        for sign in [-1, 1] {
            // Do not run through the bombing line to balance two flanks.
            if sign * side < -self.len && u.pos.d(self.bomber) <= (r + 4).pow(2) {
                continue;
            }
            let count = self
                .reserved
                .iter()
                .filter(|p| self.cross(**p) * sign > 0)
                .count() as i32;
            for width in lane - 1..=lane + 1 {
                for back in [0, 1, 2, 3, -1] {
                    let q = Cell(
                        anchor.0 - (sign * width * self.dy + back * self.dx) / self.len,
                        anchor.1 + (sign * width * self.dx - back * self.dy) / self.len,
                    );
                    if self.exposed(q)
                        || q.d(anchor) > r * r
                        || self.reserved.iter().any(|p| p.d(q) < 4)
                        || t.w.units.iter().any(|o| o.pos == q && o.id != u.id)
                        || !barrier::safe(t, self.base, q)
                        || t.intel.knowledge.avoid(u.pos, q)
                    {
                        continue;
                    }
                    let distance = q.d(u.pos).isqrt();
                    let score = distance * (if dodge { 5 } else { 2 })
                        + (width - lane).abs() * 6
                        + back.abs() * 2
                        + count * 5
                        + i32::from(back < 0) * 5;
                    let key = (score, q);
                    if best.is_none_or(|b| key < b) {
                        best = Some(key);
                    }
                }
            }
        }
        let (_, site) = best?;
        self.reserved.push(site);
        Some(Place { site, dodge })
    }
}
