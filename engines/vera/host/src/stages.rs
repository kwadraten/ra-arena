//! Reviewed, clocked stages. Object bindings never leave the adjudicator.
use crate::scenario;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use vera20k_core::{
    map::entities::EntityCategory,
    sim::{intern::InternedId, world::Simulation},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stage {
    pub until_frame: u64,
    pub require: Combine,
    pub goals: Vec<Goal>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Combine {
    All,
    Any,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase", tag = "kind", deny_unknown_fields)]
pub enum Goal {
    Hold {},
    Eliminate {},
    Score { points: i32 },
    Protect { x: u16, y: u16 },
    Capture { x: u16, y: u16 },
}

impl Goal {
    pub(crate) fn cell(self) -> Option<(u16, u16)> {
        match self {
            Self::Capture { x, y } | Self::Protect { x, y } => Some((x, y)),
            _ => None,
        }
    }
}

pub fn check(stages: &[Stage], deadline: u64) -> Result<()> {
    ensure!((1..=scenario::MAX_STAGES).contains(&stages.len()), "invalid stage count");
    let mut previous = 0;
    for stage in stages {
        ensure!(
            stage.until_frame > previous && (1..=scenario::MAX_GOALS).contains(&stage.goals.len()),
            "invalid stage boundary or size"
        );
        previous = stage.until_frame;
        for (i, &goal) in stage.goals.iter().enumerate() {
            ensure!(
                !stage.goals[..i].contains(&goal)
                    && !matches!(goal,Goal::Score{points} if points<=0)
                    && goal.cell().is_none_or(|(x, y)| x <= scenario::MAX_COORDINATE && y <= scenario::MAX_COORDINATE),
                "invalid stage goal"
            );
        }
    }
    ensure!(previous == deadline, "last stage must end on deadline");
    Ok(())
}

#[derive(Default)]
pub struct Progress {
    bindings: Vec<Vec<Option<u64>>>,
    broken: u8,
    index: usize,
}

impl Progress {
    pub fn bind(stages: &[Stage], sim: &Simulation) -> Result<Self> {
        let mut bindings = Vec::new();
        for stage in stages {
            let mut ids = Vec::new();
            for &goal in &stage.goals {
                let Some((x, y)) = goal.cell() else {
                    ids.push(None);
                    continue;
                };
                let mut matches = sim.entities().iter_sorted().filter(|(id, e)| {
                    e.category() == EntityCategory::Structure
                        && crate::contacts::in_world(sim, *id, e)
                        && e.position.rx() as i32 == i32::from(x)
                        && e.position.ry() as i32 == i32::from(y)
                });
                let id = matches.next().map(|(id, _)| id);
                ensure!(
                    id.is_some() && matches.next().is_none(),
                    "scenario requires a unique starting structure"
                );
                ids.push(id);
            }
            bindings.push(ids);
        }
        Ok(Self {
            bindings,
            ..Self::default()
        })
    }

    pub fn stage(&self) -> u8 {
        self.index as u8 + 1
    }

    pub fn advance(
        &mut self,
        stages: &[Stage],
        sim: &Simulation,
        owners: &[InternedId],
        teams: &[u8],
        team: u8,
        enemy_alive: bool,
    ) -> Option<bool> {
        let mut owned = 0u8;
        for (i, &id) in self.bindings[self.index].iter().enumerate() {
            if let Some(e) = id.and_then(|id| sim.entities().get(id))
                && crate::contacts::in_world(sim, id.unwrap(), e)
                && owners
                    .iter()
                    .zip(teams)
                    .any(|(&owner, &t)| owner == e.owner() && t == team)
            {
                owned |= 1 << i;
            }
        }
        let score: i64 = owners
            .iter()
            .zip(teams)
            .filter(|(_, t)| **t == team)
            .filter_map(|(o, _)| sim.houses().get(o))
            .map(|h| i64::from(h.economy().score()))
            .sum();
        self.resolve(stages, sim.session().tick(), enemy_alive, score, owned)
    }

    fn resolve(
        &mut self,
        stages: &[Stage],
        frame: u64,
        enemy_alive: bool,
        score: i64,
        owned: u8,
    ) -> Option<bool> {
        let stage = &stages[self.index];
        self.broken |= !owned;
        if frame < stage.until_frame {
            return None;
        }
        let mut met = stage.goals.iter().enumerate().map(|(i, goal)| match goal {
            Goal::Hold {} => true,
            Goal::Eliminate {} => !enemy_alive,
            Goal::Score { points } => score >= i64::from(*points),
            Goal::Protect { .. } => self.broken & (1 << i) == 0,
            Goal::Capture { .. } => owned & (1 << i) != 0,
        });
        let passed = match stage.require {
            Combine::All => met.all(|v| v),
            Combine::Any => met.any(|v| v),
        };
        if !passed || self.index + 1 == stages.len() {
            return Some(passed);
        }
        self.index += 1;
        self.broken = 0;
        None
    }
}

#[test]
fn timed_groups_and_lost_ownership() {
    use Goal::*;
    let stages = [
        Stage {
            until_frame: 2,
            require: Combine::Any,
            goals: vec![Score { points: 100 }, Capture { x: 1, y: 2 }],
        },
        Stage {
            until_frame: 4,
            require: Combine::All,
            goals: vec![Eliminate {}, Protect { x: 1, y: 2 }, Hold {}],
        },
    ];
    check(&stages, 4).unwrap();
    assert!(check(&stages, 3).is_err());
    for (mask, score, owned, alive, expected) in [
        (0, 99, 2, false, false),
        (0, 100, 2, false, true),
        (2, 0, 0, false, false),
        (2, 0, 2, true, false),
    ] {
        let mut p = Progress::default();
        assert_eq!(p.resolve(&stages, 1, true, 1000, 0), None);
        let first = p.resolve(&stages, 2, true, score, mask);
        if first == Some(false) {
            assert_eq!((mask, score), (0, 99));
            continue;
        }
        assert_eq!(p.stage(), 2);
        assert_eq!(p.resolve(&stages, 3, true, 0, owned), None);
        assert_eq!(p.resolve(&stages, 4, alive, 0, 2), Some(expected));
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn tracked_site_changes_owner_and_score() {
    use crate::config::{MatchConfig, game_dir};
    use vera20k_core::sim::world::{FrameEffects, TickLane};
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/vera-match.json");
    let cfg = MatchConfig::load(&path).unwrap();
    let mut game = crate::launch::launch(&game_dir(None).unwrap(), &cfg).unwrap();
    let rt = &mut game.scene.runtime;
    let (x, y) = game.starts[0];
    let id = rt
        .simulation
        .spawn_object_at_height(
            "GAPILE",
            game.owners[1],
            x + 3,
            y + 1,
            0,
            0,
            &rt.resources.rules,
        )
        .unwrap();
    let pos = rt.simulation.entities().get(id).unwrap().position;
    let (x, y) = (pos.rx() as u16, pos.ry() as u16);
    let stages = [
        Stage {
            until_frame: 1,
            require: Combine::All,
            goals: vec![Goal::Capture { x, y }, Goal::Score { points: 150 }],
        },
        Stage {
            until_frame: 3,
            require: Combine::All,
            goals: vec![Goal::Protect { x, y }],
        },
    ];
    let mut progress = Progress::bind(&stages, &rt.simulation).unwrap();
    assert_eq!(progress.bindings, vec![vec![Some(id), None], vec![Some(id)]]);
    for (i, owner) in [0, 1, 0].into_iter().enumerate() {
        rt.simulation.change_owner_with_rules(
            id,
            game.owners[owner],
            &rt.resources.rules,
            None,
            &mut FrameEffects::empty(),
        );
        rt.simulation.set_house_score(game.owners[0], 150);
        rt.advance_frame(
            &[],
            cfg.tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        )
        .unwrap();
        assert_eq!(
            rt.simulation.entities().get(id).unwrap().owner(),
            game.owners[owner]
        );
        let result = progress.advance(&stages, &rt.simulation, &game.owners, &[0, 1], 0, true);
        assert_eq!(result, (i == 2).then_some(false));
        assert_eq!(progress.stage(), 2);
    }
}
