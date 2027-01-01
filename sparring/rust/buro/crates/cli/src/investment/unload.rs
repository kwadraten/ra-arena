//! First full observation only. A second hauler can reserve an apparently
//! empty pad while still far away. A capability is not proof of admission.
use super::*;
mod retirement;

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
            || w.count_codes(t.book.codes_of_role(Role::Miner)) != 1
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) != 1
        {
            return None;
        }
        let (&id, &u) = t
            .ids
            .units
            .iter()
            .find(|(_, u)| t.book.has_role(u.code, Role::Miner))?;
        let &home = w
            .bases
            .iter()
            .find(|o| t.book.kind(o.code) == Kind::Refinery)?;
        let cap = t.book.profile(u).storage;
        if cap <= 0
            || !(0..=cap).contains(&num(u.raw, "cargo")?)
            || !t.book.deposits_at(u.code, home.code)
            || t.book.free_unit(home.code) != Some(u.code)
            || t.book.kind(home.code) != Kind::Refinery
            || home.hp != Some(100)
        {
            return None;
        }
        let allied = t
            .book
            .codes_of_kind(Kind::Refinery)
            .first()
            .is_some_and(|code| code == home.code);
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
