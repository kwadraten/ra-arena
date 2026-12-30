//! Project questions into gaps in our view. A hypothesis has neither a unit
//! identity nor a target alias. Rebuild it from the current posterior and
//! coverage each observation, so revisiting an empty area retires the probe.
use super::*;
use crate::params::P;
use std::cmp::Reverse;
mod district;

/// Fastest serial start available to a living rival, using public rules.
/// This is a time to review cover, never evidence of a ship or a target.
pub(super) fn naval_deadline(w: &World, b: &Book) -> Option<u32> {
    use crate::knowledge::{Country, DECK_CODES, SEA_CAPITAL_CODES, yard_links_for};
    let allies = list(w.view, "allies");
    list(w.view, "players")
        .iter()
        .filter_map(|p| {
            let country = Country::rival(p)?;
            let side = country.faction()?;
            if allies.iter().any(|a| a == text(p, "name")) {
                return None;
            }
            let y = yard_links_for(side);
            let radar = if country == Country::America {
                DECK_CODES[0]
            } else {
                y.radar
            };
            b.opening_time(
                text(p, "country"),
                &[
                    y.yard, y.power, y.barracks, y.refinery, y.factory, radar, y.naval, y.lab,
                ],
                SEA_CAPITAL_CODES[side.slot()],
            )
        })
        .min()
}

/// Priority is relative observation value, not a probability of occupation.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Question {
    Approach,
    Landing,
    Economy,
    Technology,
    Production,
    AirDefence,
}
impl Question {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Approach => "approach",
            Self::Landing => "landing",
            Self::Economy => "income",
            Self::Technology => "technology",
            Self::Production => "production",
            Self::AirDefence => "airDefence",
        }
    }
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) struct Probe {
    pub at: Cell,
    pub question: Question,
    pub priority: i32,
}
impl Probe {
    pub(crate) fn urgent(self) -> bool {
        matches!(self.question, Question::Approach | Question::Landing)
    }
}

const KEEP: usize = 8;
const SEPARATION: i32 = 8 * 8;

#[derive(Default)]
struct Candidates(Vec<Probe>);
impl Candidates {
    fn propose(&mut self, p: Probe) {
        // One observer can settle overlapping hypotheses. Correlated sightings
        // cannot make a bottleneck worth more simply by being numerous.
        let key = |a: &Probe| (Reverse(a.priority), a.question, a.at);
        if self
            .0
            .iter()
            .any(|q| q.at.d(p.at) < SEPARATION && key(q) <= key(&p))
        {
            return;
        }
        self.0.retain(|q| q.at.d(p.at) >= SEPARATION);
        let pos = self.0.partition_point(|q| key(q) < key(&p));
        if pos < KEEP {
            self.0.insert(pos, p);
            self.0.truncate(KEEP)
        }
    }
}

impl Knowledge {
    /// A movement estimate needs one current, unambiguous sighting. Never
    /// follow an old alias or pick a heading from overlapping units.
    pub(crate) fn current_track(&self, target: Target, now: u32) -> Option<&Contact> {
        let owner = text(target.object.raw, "owner");
        if !target.enemy || target.object.hp == Some(0) || target.stats.building || owner.is_empty()
        {
            return None;
        }
        let mut matches = self.contacts.iter().filter(|c| {
            c.seen == now
                && !c.fixed
                && c.cell == target.center()
                && c.code == target.object.code
                && c.owner == owner
                && c.quality == 100
                && c.health > 0
        });
        let only = matches.next()?;
        matches.next().is_none().then_some(only)
    }
}

pub(crate) fn straight(c: &Contact, now: u32, speed: i32) -> Option<Cell> {
    project(c, now, speed, 96)
}

/// Aim a short approach only. Beyond 96 frames send a scout to check.
pub(crate) fn project(c: &Contact, now: u32, speed: i32, horizon: u32) -> Option<Cell> {
    // Association reports displacement per 16 frames. A turn, a lost
    // association or a stationary last sample does not license a heading.
    let age = now.checked_sub(c.seen)?;
    if speed <= 0 || age > 240 || c.trail.samples < 2 || c.trail.gap > 32 {
        return None;
    }
    let v = c.trail.velocity?;
    let norm = point(v).distance(point(Cell(0, 0)));
    if norm == 0 {
        return None;
    }
    let frames = (age + horizon.min(96)).min(256) as i32;
    let travel = (norm / 16).min(speed).saturating_mul(frames);
    let next = |x: i32, d: i32| x + (i64::from(d) * i64::from(travel) / i64::from(norm)) as i32;
    Some(Cell(next(c.cell.0, v.0), next(c.cell.1, v.1)))
}

fn fresh_gap(g: &Geography, now: u32, p: Cell, unseen: u32) -> bool {
    g.unscouted(p, now, unseen) && g.surveyable(p)
}

const DIRECTIONS: [(i32, i32); 8] = [
    (1, 0),
    (0, 1),
    (-1, 0),
    (0, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
    (1, -1),
];
fn blind_side(
    g: &Geography,
    now: u32,
    center: Cell,
    home: Cell,
    allowed: impl Fn(Cell) -> bool,
) -> Option<Cell> {
    // Factories and labs can appear outside the footprint of the last
    // sighting. Prefer an unsurveyed approach over revisiting that footprint.
    DIRECTIONS
        .iter()
        .map(|&(dx, dy)| Cell(center.0 + dx * 9, center.1 + dy * 9))
        .filter(|&p| fresh_gap(g, now, p, 512) && allowed(p))
        .max_by_key(|&p| {
            (
                g.age(p, now).unwrap_or(u32::MAX).min(2048),
                Reverse(home.d(p)),
                Reverse(p),
            )
        })
}

pub(super) fn questions(
    k: &Knowledge,
    w: &World,
    g: &Geography,
    b: &Book,
    policy: Policy,
) -> Vec<Probe> {
    let now = w.frame;
    let mut out = Candidates::default();
    let mut mines = 0;
    let check_flank =
        policy.knobs.on("air-cover") && w.count(crate::knowledge::HEAVY_AIR_CODES) > 0;
    let mut guns = Vec::new();
    for c in &k.contacts {
        if c.health <= 0 || c.quality < 25 || !k.enemies.contains_key(&c.owner) {
            continue;
        }
        let miner = b.has_role(&c.code, Role::Miner);
        let kind = b.kind(&c.code);
        // Watch an alternative approach only when a gun is actually
        // present. Stale contacts can veto flight, never create targets.
        if check_flank && c.seen == now && guns.len() < 32 {
            let radius = crate::valuation::range_cells(b.get(&c.code, &c.category, 0, None), true);
            if radius > 0 {
                guns.push((
                    c.owner.as_str(),
                    Hazard {
                        center: c.cell,
                        reach: radius + 1,
                        visible: true,
                        age: 0,
                    },
                ));
            }
        }
        if c.fixed && c.quality < 100 && fresh_gap(g, now, c.cell, 224) {
            let q = match kind {
                Kind::Oil | Kind::Refinery | Kind::Economy => Some(Question::Economy),
                Kind::Lab | Kind::Superweapon => Some(Question::Technology),
                Kind::Dock | Kind::Factory | Kind::Barracks => Some(Question::Production),
                _ => None,
            };
            if let Some(question) = q {
                out.propose(Probe {
                    at: c.cell,
                    question,
                    priority: 15 + c.quality / 12,
                });
            }
        }
        if !c.fixed
            && !miner
            && let Some(v) = c.trail.velocity
            && v != Cell(0, 0)
        {
            let s = b.get(&c.code, &c.category, 0, None);
            let carrier = s.seats > 0 && (s.naval || s.air);
            if (carrier || s.armed_on_ground() || s.engineer)
                && let Some(at) = straight(c, now, s.speed)
                && at.d(w.home) < c.cell.d(w.home)
                && at.d(w.home) <= 52 * 52
                && fresh_gap(g, now, at, now.saturating_sub(c.seen).saturating_add(1))
            {
                out.propose(Probe {
                    at,
                    question: if carrier {
                        Question::Landing
                    } else {
                        Question::Approach
                    },
                    priority: 24 + c.quality / 12,
                });
            }
        }
        // At most eight ore searches, even after reacquiring a large convoy.
        if (miner || kind == Kind::Refinery)
            && !g.atlas.oil_only
            && !policy.megawealth()
            && mines < 8
        {
            mines += 1;
            let field = g
                .atlas
                .fields
                .iter()
                .take(96)
                .filter(|f| f.cells > 0 && f.pos.d(c.cell) <= 22 * 22 && f.pos.d(w.home) > 16 * 16)
                .filter(|f| fresh_gap(g, now, f.pos, 256))
                .min_by_key(|f| (f.pos.d(c.cell), Reverse(f.gems), f.pos));
            if let Some(f) = field {
                let fragile = k.enemies.get(&c.owner).is_some_and(|e| e.workers <= 2);
                out.propose(Probe {
                    at: f.pos,
                    question: Question::Economy,
                    priority: 16
                        + i32::from(miner) * 3
                        + i32::from(fragile) * 3
                        + i32::from(f.gems > 0),
                });
            }
        }
    }
    for (owner, e) in k.enemies.iter().take(8) {
        let anchor = e.capital.or_else(|| district::center(k, owner, b, w.home));
        // Probe from the ground before buying more airframes for a screened
        // base. An isolated gun is a useful landmark, never a new base.
        if let Some((_, gun)) = guns
            .iter()
            .filter(|(who, h)| *who == owner.as_str() && h.center.d(w.home) > 16 * 16)
            .min_by_key(|(_, h)| (h.center.d(anchor.unwrap_or(w.home)), h.center))
            && anchor.is_none_or(|center| gun.blocks(w.home, center))
            && let Some(at) = blind_side(g, now, anchor.unwrap_or(gun.center), w.home, |p| {
                guns.iter().all(|(_, h)| !h.blocks(w.home, p))
            })
        {
            out.propose(Probe {
                at,
                question: Question::AirDefence,
                priority: 21,
            });
        }
        let Some(center) = anchor else {
            continue;
        };
        if !g.atlas.oil_only
            && !policy.megawealth()
            && !k.contacts.iter().any(|c| {
                c.owner == *owner
                    && c.health > 0
                    && c.quality >= 25
                    && (b.has_role(&c.code, Role::Miner) || b.kind(&c.code) == Kind::Refinery)
            })
        {
            district::income(g, w, center, &mut out);
        }
        let tech = policy.knobs.on("technology")
            && e.observed_labs == 0
            && k.tech_threat(
                owner,
                now,
                policy.knobs.get(P::TechnologyPredictionHorizon).max(0) as u32,
                policy
                    .knobs
                    .get(P::TechnologyThreatBeliefBps)
                    .clamp(0, 10000) as u32,
            );
        let unknown = e.factories == 0 && (e.grounds > 0 || e.air > 0 || e.forecast_hidden() > 0);
        if (tech || unknown)
            && let Some(at) = blind_side(g, now, center, w.home, |_| true)
        {
            let question = if tech {
                Question::Technology
            } else {
                Question::Production
            };
            out.propose(Probe {
                at,
                question,
                priority: 15
                    + i32::from(tech) * 4
                    + (e.belief.entropy_bps as i32).clamp(0, 10000) / 2500,
            });
        }
    }
    out.0
}

#[cfg(test)]
mod tests;
