//! Two-team, frame-based objectives driven by the simulation, never map script text.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use vera20k_core::{
    sim::{intern::InternedId, world::Simulation},
    skirmish_launch::{LaunchStartPosition, LaunchTeam, SkirmishLaunchSession},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Defense {
    pub version: u8,
    pub map_sha256: String,
    pub rules_hash: String,
    pub team: u8,
    pub phase_frame: Option<u64>,
    pub deadline_frame: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<crate::stages::Stage>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decision {
    pub frame: u64,
    pub stage: u8,
    pub winning_team: Option<u8>,
    pub reason: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proof {
    pub policy: Defense,
    pub decision: Decision,
}

impl Defense {
    // Replay diagnostics mirror DefensePolicy.Project. Never serialize the
    // private goal directly: its coordinates and future stages are hidden.
    pub(crate) fn public_goals(&self, team: u8, frame: u64) -> Result<serde_json::Value> {
        use crate::stages::{Combine, Goal};
        use serde_json::json;
        let defending = team == self.team;
        let role = if defending { "defender" } else { "attacker" };
        let mut goals = Vec::new();
        let item = |id: String, kind: &str, stage: usize, deadline: u64| json!({"id":id, "kind":kind, "stage":stage, "status":"active", "source":"arena", "deadlineFrame":deadline});
        if self.version == 1 {
            let stage = if self.phase_frame.is_some_and(|f| frame >= f) {
                2
            } else {
                1
            };
            let (kind, end) = match self.phase_frame {
                Some(f) if frame < f => ("phase_transition", f),
                _ => (
                    if defending { "hold" } else { "eliminate" },
                    self.deadline_frame,
                ),
            };
            goals.push(item("defense".into(), kind, stage, end));
        } else {
            let index = self.stages.partition_point(|s| s.until_frame <= frame);
            let group = self
                .stages
                .get(index)
                .context("decision after final objective")?;
            let stage = index + 1;
            let kind = match group.require {
                Combine::All => "all",
                Combine::Any => "any",
            };
            goals.push(item(format!("s{stage}"), kind, stage, group.until_frame));
            let mut sites = Vec::new();
            for goal in self.stages[..=index].iter().flat_map(|s| &s.goals) {
                if let Some(cell) = goal.cell() {
                    if !sites.contains(&cell) {
                        sites.push(cell);
                    }
                }
            }
            for (i, goal) in group.goals.iter().enumerate() {
                let kind = match goal {
                    Goal::Hold {} => "hold",
                    Goal::Eliminate {} => "eliminate",
                    Goal::Score { .. } => "score",
                    Goal::Protect { .. } => "protect",
                    Goal::Capture { .. } => "capture",
                };
                let mut row = item(
                    format!("s{stage}g{}", i + 1),
                    kind,
                    stage,
                    group.until_frame,
                );
                if let Some(cell) = goal.cell() {
                    let id = sites
                        .iter()
                        .position(|c| *c == cell)
                        .context("missing site")?
                        + 1;
                    row["publicTarget"] = json!(format!("site{id}"));
                } else if let Goal::Score { points } = goal {
                    row["publicTarget"] = json!(points.to_string());
                }
                goals.push(row);
            }
        }
        Ok(json!({"role":role,"objectiveState":"available","objectives":goals}))
    }

    pub fn check(&self, map: &str, rules: u64, teams: &[u8]) -> Result<()> {
        ensure!(
            ((self.version == 1 && self.stages.is_empty())
                || (self.version == 2 && self.phase_frame.is_none()))
                && self.map_sha256 == map
                && self.rules_hash == format!("{rules:016x}"),
            "defense policy does not match map, rules or version"
        );
        ensure!(
            self.team <= 1
                && teams.contains(&0)
                && teams.contains(&1)
                && teams.iter().all(|&t| t <= 1),
            "defense requires teams 0 and 1"
        );
        ensure!(
            (1..=216000).contains(&self.deadline_frame)
                && self
                    .phase_frame
                    .is_none_or(|f| f > 0 && f < self.deadline_frame),
            "invalid defense clock"
        );
        if self.version == 2 {
            crate::stages::check(&self.stages, self.deadline_frame)?;
        }
        Ok(())
    }

    pub fn evaluate(
        &self,
        sim: &Simulation,
        owners: &[InternedId],
        teams: &[u8],
        progress: &mut crate::stages::Progress,
    ) -> Result<Option<Decision>> {
        ensure!(owners.len() == teams.len(), "missing defense seats");
        let mut alive = [false; 2];
        for (owner, &team) in owners.iter().zip(teams) {
            let house = sim.houses().get(owner).context("missing defense house")?;
            alive[team as usize] |= !house.is_defeated() && !house.has_lost();
        }
        let frame = sim.session().tick();
        if self.version == 1 {
            return Ok(self.decide(frame, alive));
        }
        let stage = progress.stage();
        if !alive[self.team as usize] {
            let mut loss = self.decide(frame, alive).expect("defending team defeated");
            loss.stage = stage;
            return Ok(Some(loss));
        }
        Ok(progress
            .advance(
                &self.stages,
                sim,
                owners,
                teams,
                self.team,
                alive[(1 - self.team) as usize],
            )
            .map(|passed| Decision {
                frame,
                stage,
                winning_team: Some(if passed { self.team } else { 1 - self.team }),
                reason: if passed {
                    "stages_completed"
                } else {
                    "stage_failed"
                }
                .into(),
            }))
    }

    fn decide(&self, frame: u64, alive: [bool; 2]) -> Option<Decision> {
        // Resolve the whole frame before testing the deadline. Losing the
        // defenders on the deadline fails the objective. A mutual loss draws.
        let (winning_team, reason) = if !alive[self.team as usize] {
            if alive[(1 - self.team) as usize] {
                (Some(1 - self.team), "defenders_lost")
            } else {
                (None, "mutual_loss")
            }
        } else if frame >= self.deadline_frame {
            (Some(self.team), "held_until_deadline")
        } else {
            return None;
        };
        Some(Decision {
            frame,
            stage: if self.phase_frame.is_some_and(|f| frame >= f) {
                2
            } else {
                1
            },
            winning_team,
            reason: reason.into(),
        })
    }
}

pub fn teams_and_starts(session: &SkirmishLaunchSession) -> Result<(Vec<u8>, Vec<u8>)> {
    session
        .humans
        .iter()
        .map(|h| (h.slot.team, h.slot.start_position))
        .chain(session.opponents.iter().map(|a| (a.team, a.start_position)))
        .map(|(team, start)| match (team, start) {
            (LaunchTeam::Team(t), LaunchStartPosition::Position(p)) => Ok((t, p)),
            _ => anyhow::bail!("defense requires explicit team and start"),
        })
        .collect()
}

#[test]
fn same_frame_loss_precedes_deadline_and_phase_is_not_a_win() {
    let d = Defense {
        version: 1,
        map_sha256: "m".into(),
        rules_hash: "0000000000000001".into(),
        team: 0,
        phase_frame: Some(32),
        deadline_frame: 64,
        stages: vec![],
    };
    d.check("m", 1, &[0, 1]).unwrap();
    assert!(d.check("m", 2, &[0, 1]).is_err());
    assert!(d.check("m", 1, &[0, 0]).is_err());
    assert!(d.decide(32, [true, true]).is_none());
    assert!(d.decide(48, [true, false]).is_none());
    assert_eq!(d.decide(64, [true, false]).unwrap().winning_team, Some(0));
    assert_eq!(d.decide(64, [false, true]).unwrap().winning_team, Some(1));
    assert_eq!(d.decide(64, [false, false]).unwrap().winning_team, None);
}

#[test]
fn replay_objectives_keep_site_aliases_without_exposing_later_stages() {
    use crate::stages::{Combine, Goal, Stage};
    let policy = Defense {
        version: 2,
        map_sha256: "m".into(),
        rules_hash: "0000000000000001".into(),
        team: 0,
        phase_frame: None,
        deadline_frame: 64,
        stages: vec![
            Stage {
                until_frame: 32,
                require: Combine::Any,
                goals: vec![Goal::Protect { x: 123, y: 234 }],
            },
            Stage {
                until_frame: 64,
                require: Combine::All,
                goals: vec![
                    Goal::Capture { x: 432, y: 321 },
                    Goal::Protect { x: 123, y: 234 },
                ],
            },
        ],
    };
    policy.check("m", 1, &[0, 1]).unwrap();
    let opening = policy.public_goals(1, 0).unwrap();
    assert_eq!(opening["objectives"][1]["publicTarget"], "site1");
    assert_eq!(opening["role"], "attacker");
    assert!(!opening.to_string().contains("capture"));
    let current = policy.public_goals(0, 32).unwrap();
    assert_eq!(current["objectives"][1]["publicTarget"], "site2");
    assert_eq!(current["objectives"][2]["publicTarget"], "site1");
    for secret in ["123", "234", "432", "321"] {
        assert!(!current.to_string().contains(secret));
    }
    assert!(policy.public_goals(0, 64).is_err());
}
