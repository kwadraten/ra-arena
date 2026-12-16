//! First full observation only. A second hauler can reserve an apparently
//! empty pad while still far away. A capability is not proof of admission.
use super::*;

#[derive(Default)]
pub(super) struct Berth {
    stable: Option<(Actor, Cell, bool, u32, u32)>,
}

pub(super) fn clear(t: &Turn, u: Object, home: Object) -> bool {
    let gate = dock(home);
    t.book.deposits_at(u.code, home.code)
        && home.category == "building"
        && home.hp == Some(100)
        && t.map.visible(gate)
        && t.map.walk(gate)
        && !t.map.obstruction(gate)
        && t.w.units.iter().all(|o| o.id == u.id || o.pos != gate)
        && !t.w.targets.values().any(|o| o.pos == gate)
        && !t.intel.knowledge.avoid(u.pos, gate)
        && danger(t, home.pos) == 0
        && danger(t, u.pos) == 0
}
impl Berth {
    /// This clock is reset by any gap, alternative customer, missing cargo,
    /// healthy-looking replacement at a different position, or track loss.
    pub(super) fn sample(&mut self, t: &Turn) -> Option<Actor> {
        let old = self.stable.take();
        let w = t.w;
        if !t.policy.knobs.on("unload")
            || !t.policy.knobs.on("economy")
            || w.count(MINER) != 1
            || w.count(REFINERY) != 1
        {
            return None;
        }
        let (&id, &u) = t.ids.units.iter().find(|(_, u)| MINER.contains(&u.code))?;
        let &home = w.bases.iter().find(|o| REFINERY.contains(&o.code))?;
        let cap = t.book.profile(u).storage;
        if !matches!(
            (u.code, home.code, cap),
            ("CMIN", "GAREFN", 20) | ("HARV", "NAREFN", 40)
        ) || !(0..=cap).contains(&num(u.raw, "cargo")?)
            || !t.book.deposits_at(u.code, home.code)
            || home.hp != Some(100)
        {
            return None;
        }
        let allied = u.code == "CMIN";
        let since = match old {
            Some((last, pos, kind, first, f))
                if last == id
                    && home.pos == pos
                    && kind == allied
                    && t.ids.elapsed == 16
                    && t.ids.previous.contains_key(&id)
                    && f.checked_add(16) == Some(w.frame) =>
            {
                first
            }
            _ => w.frame,
        };
        self.stable = Some((id, home.pos, allied, since, w.frame));
        (w.frame.saturating_sub(since) >= (t.book.builds as u32 + 48).max(160)
            && u.can("enter")
            && t.map.visible(home.pos)
            && u.pos.d(dock(home)) > 4
            && w.surplus.is_some_and(|x| x >= 0)
            && clear(t, u, home))
        .then_some(id)
    }
}
