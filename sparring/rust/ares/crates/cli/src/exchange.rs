//! One adapter serves both the exhaustive offline exchange table and the
//! bounded, observation-conditioned production planner. Missing evidence
//! remains explicit. Opportunity-specific abilities never masquerade as DPS.
use crate::rules::{Book, Effect, Spawn, Stats};
use ares_search::{
    Hit, SCALE,
    exchange::{Loss, Side, Stance, Trajectory, Trial, duel},
};
mod audit;
pub mod procurement;
pub use audit::export;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Model {
    Direct,
    Spawn,
    Crush,
    Conditional,
    Utility,
    Immune,
    NoChannel,
    Unsupported,
    Unknown,
}
impl Model {
    fn label(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Spawn => "spawn_envelope",
            Self::Crush => "crush_only",
            Self::Conditional => "conditional",
            Self::Utility => "utility",
            Self::Immune => "immune",
            Self::NoChannel => "no_channel",
            Self::Unsupported => "unsupported",
            Self::Unknown => "unknown_body",
        }
    }
    fn priced(self) -> bool {
        matches!(
            self,
            Self::Direct | Self::Crush | Self::Immune | Self::NoChannel | Self::Utility
        )
    }
}

#[derive(Clone, Copy)]
struct Profile<'a> {
    book: &'a Book,
    code: &'a str,
    s: &'a Stats,
    rack: Option<&'a Spawn>,
    health: i32,
}
impl<'a> Profile<'a> {
    fn new(book: &'a Book, code: &'a str, s: &'a Stats) -> Self {
        Self {
            s,
            book,
            code,
            rack: book.spawn(code),
            health: s.full,
        }
    }
    fn cost(self) -> Option<i32> {
        (self.s.cost_known && self.s.price > 0).then_some(self.s.price)
    }
    fn side(self, other: Self) -> Arm {
        let a = self.s;
        let b = other.s;
        let mut actor = Side {
            hp: self.health.max(1),
            ammo: (a.ammo >= 0).then_some(a.ammo as u32),
            speed: if a.building { 0 } else { a.speed },
            death: a.blast(b),
            ..Side::default()
        };
        if !a.body_known || !b.body_known {
            return Arm {
                actor,
                model: Model::Unknown,
            };
        }
        let cross_domain = a.naval != b.naval && !a.amphibious && !b.amphibious;
        actor.crush = a.crush
            && b.crushable
            && !cross_domain
            && !a.air
            && !b.air
            && !b.building
            && a.speed > 0;
        let selected = a.selected(b);
        // Spawner triggers use a separate damage table, timing and target lock.
        if let Some(trigger) = selected.filter(|slot| slot.spawner) {
            let Some(rack) = self.rack else {
                return Arm {
                    actor,
                    model: if self.book.sortie(self.code, a, b).is_some() {
                        Model::Conditional
                    } else {
                        Model::Unsupported
                    },
                };
            };
            let Some(wh) = rack.blast(a.veteran, b) else {
                return Arm {
                    actor,
                    model: Model::Unsupported,
                };
            };
            if wh.damage == 0 {
                return Arm {
                    actor,
                    model: Model::Immune,
                };
            }
            actor.hit = Hit {
                damage: wh.damage,
                burst: rack.simultaneous as u8,
                reload: rack.cycle(trigger),
                range: trigger.range,
                min: trigger.min,
                edge: wh.edge,
                splash: wh.radius,
                no_auto: !a.passive,
                ..Default::default()
            };
            actor.trajectory = Trajectory::Fixed {
                speed: rack.speed,
                prep: rack.prep,
                child: true,
            };
            return Arm {
                actor,
                model: Model::Spawn,
            };
        }
        let hit = a.hit(b);
        if hit.damage > 0 {
            let Some(p) = selected else {
                return Arm {
                    actor,
                    model: Model::Unsupported,
                };
            };
            actor.hit = hit;
            let time = p.flight(hit.range);
            let speed = time
                .filter(|&n| n > 0)
                .map_or(p.shot_speed, |n| (hit.range / n).max(1));
            if !p.inviso && speed > 0 {
                actor.trajectory = if p.arcing || p.inaccurate {
                    Trajectory::Fixed {
                        speed,
                        prep: 0,
                        child: false,
                    }
                } else {
                    Trajectory::Tracked { speed }
                };
            }
            return Arm {
                actor,
                model: Model::Direct,
            };
        }
        if actor.crush {
            return Arm {
                actor,
                model: Model::Crush,
            };
        }
        let special = a.can_control(b)
            || a.can_parasite(b)
            || a.channel(b).is_some()
            || a.engineer && b.capturable
            || a.spy && b.spyable
            || a.demolition && b.building
            || a.explodes && actor.death.damage > 0
            || a.deployer && a.deployed.damage(b) > 0;
        let slots = [a.primary, a.secondary];
        let model = if special {
            Model::Conditional
        } else if a.engineer || a.spy {
            Model::Utility
        } else if selected.is_some_and(|s| {
            s.base > 0 && s.damage(b) == 0
                || s.status == crate::rules::Status::Frenzy && (b.immune_to_control() || b.building)
        }) {
            Model::Immune
        } else if selected
            .is_some_and(|s| s.effect == Effect::Other || s.effect == Effect::Damage && s.base > 0)
        {
            Model::Unsupported
        } else if slots.iter().all(|s| s.base <= 0) {
            Model::Utility
        } else {
            Model::NoChannel
        };
        Arm { actor, model }
    }
}

#[derive(Clone, Copy)]
struct Arm {
    actor: Side,
    model: Model,
}

#[derive(Clone, Copy)]
struct Pair<'a> {
    source: [Profile<'a>; 2],
    arms: [Arm; 2],
}
impl<'a> Pair<'a> {
    fn new(a: Profile<'a>, b: Profile<'a>) -> Self {
        Self {
            source: [a, b],
            arms: [a.side(b), b.side(a)],
        }
    }
    fn direct(&self) -> bool {
        self.arms.iter().all(|arm| arm.model.priced())
            && self
                .arms
                .iter()
                .any(|arm| matches!(arm.model, Model::Direct | Model::Crush))
    }
    fn run(&self, params: Trial) -> Option<[Loss; 2]> {
        if self.arms.iter().any(|p| {
            matches!(
                p.model,
                Model::Unknown | Model::Unsupported | Model::Conditional
            )
        }) {
            return None;
        }
        if self
            .arms
            .iter()
            .all(|p| p.actor.hit.damage == 0 && !p.actor.crush)
        {
            return Some([Loss::default(); 2]);
        }
        duel(self.arms[0].actor, self.arms[1].actor, params)
    }
    fn debits(&self, outcome: [Loss; 2]) -> [Option<i32>; 2] {
        std::array::from_fn(|i| {
            outcome[i].proportional(self.source[i].s.full, self.source[i].cost())
        })
    }
}

fn scenario(range: i32, answer: Stance) -> Trial {
    Trial {
        range: range * SCALE,
        duration: 640,
        stance: [Stance::Close, answer],
        intercept: false,
    }
}
