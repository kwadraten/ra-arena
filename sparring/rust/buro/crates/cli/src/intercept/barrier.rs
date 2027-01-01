//! Estimate how much of a slow, short-range air raid can be stopped
//! before it reaches a productive building. The forward aim point is for
//! mobile AA. Fixed AA still covers the defended cluster.
use super::*;

#[derive(Default, Clone, Copy)]
pub(super) struct Barrier {
    pub lead: Option<Cell>,
    pub hp: i64,
    pub fixed: i64,
    pub each: i64,
    pub mobile: usize,
}

fn budget(s: Stats, x: &Stats, depth: i32) -> i64 {
    let r = radius(s, x);
    if r <= 0 || x.speed <= 0 {
        return 0;
    }
    let hit = s.hit(x);
    // A stationary gun only gets the part of the approach that lies
    // inside its range. A forward post can use both sides of that arc.
    let approach = ((r + depth.clamp(0, r)) * SCALE - x.primary.range).max(0);
    let time = approach / x.speed;
    let rounds = if time == 0 {
        0
    } else {
        1 + (time - 1) / hit.reload.max(1)
    };
    i64::from(rounds.min(128))
        * i64::from(hit.damage.clamp(0, 1_000_000))
        * i64::from(hit.burst.clamp(1, 128))
}

pub(super) fn safe(t: &Turn, base: Cell, p: Cell) -> bool {
    t.map.in_playfield(p)
        && t.map.walk(p)
        && !t.map.obstruction(p)
        && (!t.map.has_terrain() || t.intel.directive.operation.connected(base, p))
        && !t.intel.knowledge.avoid(base, p)
        && !t.w.bases.iter().any(|b| {
            b.pos.d(p) <= 4
                || t.book.kind(b.code) == Kind::Refinery
                    && crate::knowledge::unloading_pad(t.book, b.code, b.pos).d(p) < 9
        })
        && !t
            .intel
            .targets
            .iter()
            .any(|e| e.enemy && !e.stats.air && e.danger > 0 && e.center().d(p) <= 100)
}

fn pick(t: &Turn, base: Cell, from: Cell) -> Option<Cell> {
    let d = base.d(from).isqrt().max(1);
    let reach = (d - 3).clamp(0, 13);
    if reach < 3 {
        return Some(base);
    }
    let want = Cell(
        base.0 + (from.0 - base.0) * reach / d,
        base.1 + (from.1 - base.1) * reach / d,
    );
    (-3..=3)
        .flat_map(|x| (-3..=3).map(move |y| Cell(want.0 + x, want.1 + y)))
        .filter(|&p| p.d(base) <= 15 * 15 && safe(t, base, p))
        .min_by_key(|&p| (p.d(want), p.d(base), p))
}

pub(super) fn assess(t: &Turn, alarm: &Alarm, x: &Stats, goal: Cell) -> Barrier {
    if !t.policy.knobs.on("raid-intercept")
        || alarm.missile
        || !x.air
        || x.speed <= 0
        || x.full < 800
        || x.primary.range > 3 * SCALE
        || x.primary.base <= 0
    {
        return Barrier::default();
    }
    let from = alarm.approach;
    let age = t.w.frame.saturating_sub(alarm.seen);
    let hp: i64 = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.code == alarm.payload && e.center().d(from) <= 18 * 18)
        .take(5)
        .map(|e| i64::from(x.full) * i64::from(e.object.hp.unwrap_or(100).clamp(1, 100)) / 100)
        .sum();
    let hp = if hp > 0 { hp } else { i64::from(x.full) };
    // A vanishing contact is a reason to keep the home screen, not to
    // pursue an unseen target toward its point of origin.
    let lead = if age <= 128 {
        pick(t, goal, from).unwrap_or(goal)
    } else {
        goal
    };
    let fixed =
        t.w.bases
            .iter()
            .take(128)
            .filter_map(|&b| {
                let s = t.book.profile(b);
                let r = radius(s, x);
                (r > 0 && powered(t, s) && b.pos.d(goal) <= r * r).then(|| budget(s, x, 0))
            })
            .sum::<i64>();
    let mut each = 0i64;
    for u in t.ids.units.values() {
        let s = t.book.profile(*u);
        if !s.building && radius(s, x) > 0 {
            each = each.max(budget(s, x, 8));
        }
    }
    for q in t.w.offers.iter().take(256) {
        if q["kind"] != "produce" {
            continue;
        }
        let s = t.book.get(text(q, "type"), "", 0, None);
        if !s.building && radius(s, x) > 0 {
            each = each.max(budget(s, x, 8));
        }
    }
    let mobile = if each == 0 {
        0
    } else {
        ((hp.saturating_sub(fixed).max(0) + each - 1) / each).min(8) as usize
    };
    Barrier {
        lead: Some(lead),
        hp,
        fixed,
        each,
        mobile,
    }
}

pub(super) fn post(t: &Turn, base: Cell, lead: Cell, slot: Cell) -> Cell {
    if safe(t, base, slot) { slot } else { lead }
}
