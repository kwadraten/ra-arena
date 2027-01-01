//! Adapter boundary. Only install public type metadata and replace the map
//! services that used to be backed by the Windows host. No policy here.
use super::*;
use crate::arena::catalog::Catalog;
impl World {
    pub(crate) fn arena_damage_rate(&self, u: &Object, t: &Object) -> f64 {
        let (Some(a), Some(b)) = (self.profile(u), self.profile(t)) else {
            return 0.;
        };
        self.eligible(u, t)
            .iter()
            .filter(|w| w.rof > 0. && w.damage > 0.)
            .filter_map(|w| {
                w.verses.get(b.armor as usize).map(|v| {
                    w.damage * w.burst.max(1) as f64 * v * a.firepower
                        / (w.rof * b.protection.max(0.01))
                })
            })
            .fold(0., f64::max)
    }
    // Use the same legal profiles, armor, effects and cliff checks that
    // NexGen itself uses for its contact and formation estimates.
    pub(crate) fn arena_attack(&self, u: &Object, t: &Object) -> Option<(f64, f64)> {
        let target = self.profile(t)?;
        self.profile(u)?;
        let raw = |o: &Object| o.coordinates.map(|v| (v.x, v.y)).unwrap_or_default();
        Some(
            self.eligible(u, t)
                .into_iter()
                .filter(|a| self.clear_shot(u, raw(u), t, raw(t), a))
                .filter_map(|a| a.verses.get(target.armor as usize).map(|&v| (a.range, v)))
                .max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
                .unwrap_or((0., 0.)),
        )
    }
    // The Arena runner has a single controlled slot. Use the same resolver
    // as the lobby, with no changes to costs, income, vision or tech level.
    pub(crate) fn arena_books(&mut self, game: &Path, tier: &str, ptr: u32) -> Result<String> {
        let ordinary = self.arena_status()?;
        use crate::config::policy_books;
        if tier == "normal" {
            return Ok(ordinary);
        }
        anyhow::ensure!(matches!(tier, "hard" | "hard-legal"), "bad policy selector");
        for key in policy_books::BOOKS {
            let file = policy_books::variant(key, "Hard");
            anyhow::ensure!(
                game.join(&file).is_file(),
                "missing Kingslayer sheet {file}"
            );
        }
        self.cfg
            .spawn
            .entry("HouseHandicaps".into())
            .or_default()
            .insert(format!("Multi{}", ptr + 1), "0".into());
        let state = GameState {
            houses: vec![House {
                self_: ptr,
                array_index: ptr as i32,
                faction: "Arena".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        self.bind_lobby(game, &state);
        let active = self.books(ptr);
        let status = active.listener.status();
        let (revs, errors) = active.listener.revisions();
        anyhow::ensure!(
            active.listener.tier == Some("Hard")
                && !revs.contains(&0)
                && !errors.contains(&true)
                && !active.cfg.mode.is_empty()
                && !active.cfg.dev.is_empty()
                && active.listener.issue.is_none(),
            "Kingslayer failed to load: {status}"
        );
        Ok(format!("{} {status}", active.listener.sources()))
    }
    pub(crate) fn arena_status(&self) -> Result<String> {
        let (revs, errors) = self.listener.revisions();
        anyhow::ensure!(
            !revs.contains(&0)
                && !errors.contains(&true)
                && !self.cfg.dev.is_empty()
                && !self.cfg.mode.is_empty(),
            "workbook load failed: {} dev={} mode={}",
            self.listener.status(),
            self.cfg.dev.len(),
            self.cfg.mode.len()
        );
        Ok(self.listener.status())
    }
    pub(crate) fn arena_specs(&mut self, c: &Catalog) -> Result<()> {
        if let Some(issue) = &self.listener.issue {
            anyhow::bail!("unavailable policy: {issue}")
        }
        for t in &c.types {
            if let Some(old) = self.types.get_mut(&t.pointer_self) {
                *old = t.clone();
                if c.allowed.get(&t.pointer_self) == Some(&false) {
                    old.tech_level = -1;
                }
            }
        }
        for (&ptr, s) in &c.shapes {
            let size = Size {
                w: s.w,
                h: s.h,
                adj: s.adj,
                base: s.provider,
            };
            self.specs.insert(ptr, size);
            self.shapes.insert(
                ptr,
                ground::Foundation {
                    size,
                    body: s.body.clone(),
                    placement: s.body.clone(),
                    naval: s.naval,
                    refinery: s.refines,
                    exit: s.exit,
                },
            );
        }
        self.spec_revision = c.revision;
        self.fields_dirty = true;
        Ok(())
    }
    pub(crate) fn arena_map(
        &mut self,
        game: &Path,
        map: &NavalMapQuery,
        data: &MapData,
    ) -> Result<()> {
        let nav = Nav::new(game, map)?;
        self.ground = ground::Ground::new(map, &nav);
        self.nav = nav;
        self.seas = sea::Seas::new(map);
        self.defense_map_ready = true;
        self.init_terrain(data);
        self.fields_dirty = true;
        Ok(())
    }
}
