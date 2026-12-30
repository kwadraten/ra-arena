//! One home defence assessment for the fleet, the hiring decision and
//! the budget. Contact at a distant oil well need not be a landing here.
use super::*;

#[derive(Clone, Copy, Default)]
pub(in crate::economy) struct Shore {
    pub(super) landed: bool,
    pub(super) armour: usize,
    pub(super) overrun: bool,
    pub(super) near_vehicle: bool,
    pub(super) near_infantry: bool,
}

impl Assessment {
    pub(super) fn shore(&self, t: &Turn) -> Shore {
        *self.shore.get_or_init(|| Shore::observe(t))
    }
}

impl Shore {
    fn observe(t: &Turn) -> Self {
        let mut shore = Self::default();
        let mut defended_by_foot = 0;
        for target in &t.intel.targets {
            if !target.enemy
                || target.miner
                || target.stats.naval
                || target.stats.air
                || target.stats.aircraft
                || target.stats.primary.base <= 0
                || target.stats.building
            {
                continue;
            }
            let pos = target.center();
            // Distant guns and pumps need a unit that can cross. A second
            // local producer may still answer on its own side of the water.
            let mut local = false;
            let mut works = false;
            let mut barracks = false;
            for b in &t.w.bases {
                if b.pos.d(pos) > REACH * REACH {
                    continue;
                }
                if b.pos.d(t.w.home) <= REACH * REACH || t.map.land_reachable(b.pos) {
                    local = true;
                    break;
                }
                match t.book.kind(b.code) {
                    Kind::Factory => works = true,
                    Kind::Barracks => barracks = true,
                    _ => {}
                }
            }
            if !local && !works && !barracks {
                continue;
            }
            shore.landed = true;
            let near = local && pos.d(t.w.home) <= 22 * 22;
            match target.object.category {
                "vehicle" if t.policy.knobs.on("tank-ashore") => {
                    shore.armour += 1;
                    shore.near_vehicle |= near;
                    defended_by_foot += usize::from(local || barracks);
                }
                "infantry" => shore.near_infantry |= near,
                _ => {}
            }
        }
        shore.overrun = hunters(defended_by_foot, t.w.count(&[HUNTER])) > 0
            && count_kind(t.w, t.book, Kind::Barracks) > 0
            && offered(t, HUNTER);
        shore
    }
}
