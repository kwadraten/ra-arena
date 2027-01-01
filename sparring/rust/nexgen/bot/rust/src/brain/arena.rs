//! Adapter boundary. Only install public type metadata and replace the map
//! services that used to be backed by the Windows host. No policy here.
use super::*;
use crate::arena::catalog::Catalog;
impl World {
    pub(crate) fn arena_ground_link(&self, a: Pos, b: Pos) -> Option<bool> {
        self.seas.ground_link(a, b)
    }
    pub(crate) fn arena_tech_allows(&self, code: &str, level: i32) -> bool {
        self.by(code)
            .is_some_and(|t| (0..=level).contains(&t.tech_level) && t.build_limit != 0)
    }
    pub(crate) fn arena_sight(&self, u: &Object) -> i32 {
        let sight = number(self.catalog.get(self.name(u), "Sight")) as i32;
        if sight > 0 {
            sight.min(24)
        } else {
            6
        }
    }
    // Conservative reach for a projected route. Line of fire at the
    // scout's current cell does not imply safety around the next corner.
    pub(crate) fn arena_reach(&self, enemy: &Object, scout: &Object) -> Option<i32> {
        self.eligible(enemy, scout)
            .into_iter()
            .map(|a| a.range.ceil() as i32)
            .max()
    }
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

#[test]
fn duel_geometry_requires_positive_evidence_of_isolation() {
    let mut w = expansion::tests::fixture_world();
    let player = |self_, i| House {
        self_,
        array_index: i,
        faction: "Russians".into(),
        type_array_index: 8,
        ..Default::default()
    };
    let yard = |owner, x| Object {
        pointer_self: owner + 100,
        pointer_technotypeclass: 1,
        pointer_house: owner,
        object_type: 6,
        on_map: true,
        health: 500,
        coordinates: Some(ground::xy((x * 256, 4 * 256))),
        ..Default::default()
    };
    let map = |bridge| NavalMapQuery {
        version: 1,
        width: 30,
        height: 10,
        cells: (0..30)
            .flat_map(|x| {
                (0..10).map(move |y| {
                    let water = (10..20).contains(&x);
                    NavalTerrainCell {
                        x,
                        y,
                        water,
                        land: !water,
                        bridge: bridge && water && y == 4,
                        land_edges: 255,
                        bridge_land_edges: 255,
                        ..Default::default()
                    }
                })
            })
            .collect(),
        ..Default::default()
    };
    let rank = |w: &World, base, full_map, target| {
        let mut s = GameState {
            houses: vec![player(1, 0), player(2, 1)],
            objects: vec![yard(1, 3)],
            ..Default::default()
        };
        if let Some(x) = target {
            s.objects.push(yard(2, x));
        }
        let intel = Default::default();
        let mut snap = Snap::new(&intel, w, &s, &[], [0; 4], 0, vec![]);
        snap.duel = Some(DuelGeometry {
            enemy: 2,
            base,
            full_map,
        });
        let v = View::build(&snap, &s.houses[0]);
        let ranking = w.seas.rank(&v);
        assert_eq!(ranking.enemy_value, 0);
        assert_eq!(v.enemy.len(), usize::from(target.is_some()));
        ranking.disconnected
    };
    w.seas = sea::Seas::new(&map(false));
    assert_eq!(w.arena_ground_link((3, 4), (7, 4)), Some(true));
    assert_eq!(w.arena_ground_link((3, 4), (15, 4)), None);
    assert_eq!(w.arena_ground_link((3, 4), (26, 4)), Some(false));
    assert!(!rank(&w, None, true, None));
    assert!(!rank(&w, Some((500, 500)), true, None));
    assert!(!rank(&w, Some((7, 4)), true, None));
    assert!(!rank(&w, Some((26, 4)), false, None));
    assert!(rank(&w, Some((26, 4)), true, None));
    assert!(!rank(&w, Some((26, 4)), true, Some(7)));
    w.seas = sea::Seas::new(&map(true));
    assert_eq!(w.arena_ground_link((3, 4), (26, 4)), Some(true));
    assert!(!rank(&w, Some((26, 4)), true, None));
}
