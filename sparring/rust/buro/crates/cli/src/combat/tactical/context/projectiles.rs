//! Infer an incoming shot only when one current enemy and one current
//! friendly fit a stable public motion. The alternate reply omits the shot.
use super::*;

pub(super) fn add(c: &mut p::Context, b: &Battle, input: &Inputs) {
    for (i, &s) in input.profiles.iter().enumerate() {
        if i >= b.friendly && !input.turn.w.enemy(input.objects[i].id) {
            continue;
        }
        for (j, d) in input.profiles.iter().enumerate() {
            if (i < b.friendly) == (j < b.friendly) {
                continue;
            }
            let h = b.hit(i, j);
            if h.damage <= 0 || h.suicide || h.burst > 1 {
                continue;
            }
            let Some(slot) = s.selected(d) else { continue };
            let distance = b.actors[i].pos.distance(b.actors[j].pos);
            if let Some(time @ 1..=128) = slot.flight(distance) {
                c.flight.push((i, j, time));
            }
        }
    }
    if !input.turn.policy.knobs.on("projectiles") || !c.adversarial {
        return;
    }
    let mut match_count = vec![0usize; b.actors.len()];
    let mut projected = Vec::new();
    for &m in input.tasks.paths.iter().take(16) {
        let mut candidates = c.flight.iter().filter_map(|&(i, j, time)| {
            let h = b.hit(i, j);
            if i < b.friendly
                || h.reload < 32
                || time <= 32
                || h.damage <= 0
                || h.burst > 1
                || b.actors[i].pos.distance(b.actors[j].pos) > h.range + 3 * SCALE
            {
                return None;
            }
            let eta = m.crossing(input.objects[i].pos, input.objects[j].pos)?;
            (eta + 16 <= time).then_some((i, j, eta))
        });
        let Some(row) = candidates.next() else {
            continue;
        };
        if candidates.next().is_none() {
            match_count[row.0] += 1;
            projected.push(row);
        }
    }
    for (i, j, time) in projected {
        if match_count[i] == 1 {
            c.incoming.push((i, j, time));
        }
    }
}
