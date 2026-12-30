//! Price a probable short-game win once, before any arm selects a target.
//! Fog can conceal another site. Preserve the blast estimate, the normal
//! shot budget, and all active reservations even when the trade is justified.
use super::*;
use crate::{
    ballistics::{edge, middle},
    geography::Geography,
};

impl Intel<'_> {
    pub(crate) fn finish(&mut self, w: &World, g: &Geography, b: &Book, policy: Policy) {
        if w.frame < 4000
            || policy.short_game != Some(true)
            || !policy.knobs.on("last-site")
            || !policy.knobs.on("memory")
            || !policy.knobs.on("opponent")
        {
            return;
        }
        let Some(i) = self
            .targets
            .iter()
            .position(|t| t.enemy && !t.acceptable_blast() && t.stats.counts_as_building())
        else {
            return;
        };
        let t = self.targets[i];
        if !self.isolated(w, g, b, t) || !survive(w, b, t) {
            return;
        }
        // Offset the expected collateral once. The margin after paying it
        // is at most the ordinary replacement value of this structure.
        self.targets[i].value = price(t.stats).min(10_000) - t.chain;
        self.objective = Some(t.center());
    }

    fn isolated(&self, w: &World, g: &Geography, b: &Book, t: Target) -> bool {
        let Some((name, r)) = self.knowledge.rival(w) else {
            return false;
        };
        let players = list(w.view, "players");
        if players.len() != 2
            || !players.iter().any(|p| p["own"] == true)
            || !w.view["allies"].is_array()
            || !list(w.view, "allies").is_empty()
            || name != owner(t.object)
            || r.capital.is_some()
            || r.production900 > 0
            || r.pressure > 0
            || r.field > 0
            // Only an observed production lane can veto the local survey.
            // The general belief filter assumes an unseen factory has a
            // nonzero production floor even when no builder remains.
            || r.plausible_reserve > 0
            || g.recent_coverage(t.center(), w.frame) < 12
        {
            return false;
        }
        // A known outpost or MCV in fog vetoes the inference. Memory can
        // be capped, so check the live list independently as well.
        let mut sites = self
            .knowledge
            .contacts
            .iter()
            .filter(|c| c.short_game_site(b));
        sites.next().is_some_and(|c| {
            c.owner == name
                && c.fixed
                && c.code == t.object.code
                && c.cell == t.center()
                && c.seen == w.frame
                && c.quality == 100
        }) && sites.next().is_none()
            && !self.targets.iter().any(|e| {
                e.enemy
                    && e.object.id != t.object.id
                    && (b.base_unit(e.object.code) || e.stats.counts_as_building())
            })
    }
}

/// No friendly foundation or mobile base inside the explosion. Insist on
/// surviving firepower for a second contact even if the inference was wrong.
fn survive(w: &World, b: &Book, t: Target) -> bool {
    let core = middle(t.center(), t.stats.footprint);
    let distance = |at: Cell| point(core).distance(point(at));
    let mut home = false;
    for &o in &w.bases {
        let s = b.profile(o);
        if distance(edge(o.pos, s.footprint, core)) <= t.stats.death.radius {
            return false;
        }
        home |= s.counts_as_building();
    }
    let mut fighters = 0;
    for &o in &w.units {
        let d = distance(o.pos);
        if b.base_unit(o.code) {
            if d <= t.stats.death.radius {
                return false;
            }
            home = true;
        } else if fighters < 2 {
            let s = b.profile(o);
            if s.hit(&t.stats).damage > 0 && s.hp(o) > t.stats.blast(&s).at(d) {
                fighters += 1;
            }
        }
    }
    home && fighters >= 2
}
