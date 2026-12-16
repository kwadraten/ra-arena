//! An existing ordinary attack can continue without another order. Follow
//! only a single plausible visible target and recheck progress every turn.
//! Damage is evidence of pressure, never a claim about who fired.
use super::*;
use serde_json::{Value, json};

const STEP: u32 = 16;

fn enabled(t: &Turn) -> bool {
    t.policy.budget.algorithm == ares_search::Algorithm::Asymmetric
        && ["micro", "memory", "planning", "maintain-fire"]
            .iter()
            .all(|k| t.policy.knobs.on(k))
}

#[derive(Default)]
pub(super) struct History(BTreeMap<Actor, Track>);
struct Track {
    owner: String,
    code: String,
    pos: Cell,
    hp: i32,
    sent: u32,
    seen: u32,
    radius: i32,
    distance: i32,
    hit: Hit,
    closing: u8,
    entered: Option<u32>,
    damage: Option<u32>,
}
fn range(target: Target) -> i32 {
    if target.stats.building {
        0
    } else {
        // Public cells are quantized. Reject a contact if any other matching
        // actor could have reached the old position in the same interval.
        (target.stats.speed.saturating_mul(STEP as i32) + SCALE).clamp(2 * SCALE, 5 * SCALE)
    }
}
fn unique<'a>(
    t: &Turn<'_, 'a>,
    owner: &str,
    code: &str,
    pos: Cell,
    radius: i32,
) -> Option<Target<'a>> {
    let mut nearby = t.intel.targets.iter().copied().filter(|q| {
        q.enemy
            && q.object.code == code
            && text(q.object.raw, "owner") == owner
            && point(q.center()).distance(point(pos)) <= radius
    });
    let first = nearby.next()?;
    nearby.next().is_none().then_some(first)
}
fn regular(s: Stats, e: Target) -> Option<Hit> {
    let p = s.selected(&e.stats)?;
    let h = s.hit(&e.stats);
    (s.body_known
        && !s.air
        && !s.aircraft
        && !s.gunner
        && !s.building
        && e.enemy
        && !e.stats.air
        && !e.stats.aircraft
        && !crate::tower::disguises(e.stats)
        && p.effect == Effect::Damage
        && p.status == crate::rules::Status::None
        && !p.spawner
        && !p.inaccurate
        && !p.suicide
        && h.damage > 0
        && h.range > 0
        && (1..=192).contains(&h.reload))
    .then_some(h)
}

/// The anchor in an observation is the first foundation cell. Use
/// the same center and non-arcing reach as the siege estimator. This is
/// only for judging progress under an existing legal attack.
fn gap(u: Object, q: Target, stats: Stats, hit: Hit) -> Option<i32> {
    if !q.stats.building {
        return Some(point(u.pos).distance(point(q.center())));
    }
    let p = stats.selected(&q.stats)?;
    let (center, gap) =
        siege::structure_distance(u.pos, q.center(), q.stats.footprint, p.arcing, hit.range);
    Some(center.min(hit.range).saturating_add(gap))
}
impl Track {
    fn new(t: &Turn, u: Object, q: Target) -> Option<Self> {
        let owner = text(q.object.raw, "owner");
        let pos = q.center();
        let hp = q.object.hp?;
        let radius = range(q);
        let hit = regular(t.book.profile(u), q)?;
        if owner.is_empty()
            || hp < 0
            || u.hp? <= 35
            || unique(t, owner, q.object.code, pos, radius)?.object.id != q.object.id
        {
            return None;
        }
        Some(Self {
            owner: owner.into(),
            code: q.object.code.into(),
            pos,
            radius,
            hp,
            hit,
            sent: t.w.frame,
            seen: t.w.frame,
            distance: gap(u, q, t.book.profile(u), hit)?,
            closing: 0,
            entered: None,
            damage: None,
        })
    }

    fn update(&mut self, t: &Turn, id: Actor) -> Option<()> {
        let now = t.w.frame;
        let u = t.ids.get(id)?;
        let (last, _, _) = *t.ids.previous.get(&id)?;
        // Fixed, continuously visible buildings can survive several
        // volleys. Keep their order until the combat record expires, but
        // only if each decision still has recent evidence of progress.
        let expiry = if self.radius == 0 {
            512 - STEP
        } else {
            (self.hit.reload as u32 + 48).clamp(96, 192)
        };
        if now.checked_sub(self.seen)? != STEP
            || u.hp? <= 35
            || now.checked_sub(self.sent)? > expiry
        {
            return None;
        }
        let q = unique(t, &self.owner, &self.code, self.pos, self.radius)?;
        let hp = q.object.hp?;
        let h = regular(t.book.profile(u), q)?;
        // A visible zero bucket can still be alive and legally targeted.
        // One upward bucket in a damaged, fixed structure is compatible
        // with repairs. It never refreshes our last damage observation.
        let patch = self.radius == 0
            && q.stats.building
            && self.damage.is_some()
            && hp < 100
            && hp == self.hp + 5;
        if hp < 0
            || hp > self.hp && !patch
            || self.hit.damage != h.damage
            || self.hit.reload != h.reload
            || self.hit.range != h.range
            || self.hit.min != h.min
            || !t
                .w
                .actions(u)
                .any(|a| a["kind"] == "attack" && text(a, "target") == q.object.id)
        {
            return None;
        }
        let dist = gap(u, q, t.book.profile(u), h)?;
        if dist < h.min {
            return None;
        }
        if dist <= h.range {
            self.closing = 0;
            if self.distance > h.range {
                self.entered = Some(now);
            }
            if hp < self.hp && self.distance <= h.range {
                self.damage = Some(now);
            }
        } else {
            self.damage = None;
            self.entered = None;
            // A single step between long stalls is not evidence that
            // the intended route is clear. Never use a target moving
            // closer, or a queued move that has not started, as progress.
            self.closing = if last != u.pos
                && dist < self.distance
                && last.d(q.center()) > u.pos.d(q.center())
            {
                self.closing.saturating_add(1)
            } else {
                0
            };
        }
        self.seen = now;
        self.hp = hp;
        self.distance = dist;
        self.pos = q.center();
        Some(())
    }

    fn reason(&self) -> Option<&'static str> {
        let recent = |at: Option<u32>| at.is_some_and(|at| self.seen - at <= STEP);
        if self.distance > self.hit.range {
            return (self.closing >= 2).then_some("closing");
        }
        if recent(self.entered) {
            return Some("entered");
        }
        if recent(self.damage) {
            return Some("damage");
        }
        self.damage
            .filter(|&at| {
                self.seen - at < self.hit.reload as u32 + if self.radius == 0 { STEP } else { 0 }
            })
            .map(|_| "reload")
    }
}

impl History {
    /// During the first interval of a new stationary shot neither a
    /// submitted command nor its estimated reload proves it launched.
    /// Let search compare giving it time to fire against turning away.
    pub(super) fn settling(&self, id: Actor, q: Target) -> bool {
        self.0.get(&id).is_some_and(|r| {
            q.stats.building
                && r.radius == 0
                && r.seen.checked_sub(r.sent) == Some(STEP)
                && r.pos == q.center()
                && r.code == q.object.code
                && r.owner == text(q.object.raw, "owner")
                && r.damage.is_none()
                && !r.hit.moving
                && (r.hit.min..=r.hit.range).contains(&r.distance)
        })
    }
    pub(super) fn observe(&mut self, t: &Turn, a: &Activity) {
        if !enabled(t) || t.ids.elapsed != STEP {
            self.0.clear();
            return;
        }
        self.0.retain(|&id, r| {
            !a.riders.contains_key(&id)
                && !a.occupied.contains(&id)
                && !a.psychic.contains_key(&id)
                && !t.intel.knowledge.links.reversible.contains(&id)
                && r.update(t, id).is_some()
        });
    }

    pub(super) fn candidate<'a>(&self, f: &Fighter<'a>) -> Option<&'a str> {
        let r = self.0.get(&f.id)?;
        r.reason()?;
        let mut hits = f.targets.iter().filter(|c| {
            c.t.enemy
                && c.t.center() == r.pos
                && c.t.object.code == r.code
                && text(c.t.object.raw, "owner") == r.owner
                && matches!(c.intent, Intent::Offered(a) if a["kind"] == "attack")
        });
        let first = hits.next()?;
        hits.next().is_none().then_some(first.t.object.id)
    }
}

#[derive(Default)]
pub(super) struct Trace {
    /// Search-selected ordinary attack keys in this frame, not proposals
    /// ultimately accepted by the command arbiter.
    pub(super) chosen: BTreeMap<Actor, String>,
    /// The previous in-range attack was issued only one step ago. These
    /// commands are inside the legacy grace window. Record them separately
    /// so a retained first aim is never counted as a saved repeat.
    pub(super) first: BTreeMap<Actor, String>,
    aiming: BTreeSet<Actor>,
    aimed: Vec<Value>,
    proposed: BTreeMap<Actor, String>,
    pending: BTreeMap<Actor, String>,
    kept: BTreeMap<Actor, (String, Value)>,
    interrupted: usize,
}
impl Trace {
    pub(super) fn first_aim(&mut self, id: Actor, key: &str) {
        if self
            .first
            .get(&id)
            .is_some_and(|candidate| candidate == key)
        {
            self.aiming.insert(id);
        }
    }

    pub(super) fn propose(&mut self, t: &Turn, a: &Activity, f: &Fighter, key: &str) {
        if enabled(t)
            && !a.riders.contains_key(&f.id)
            && !a.psychic.contains_key(&f.id)
            && !t.intel.knowledge.links.reversible.contains(&f.id)
        {
            self.proposed.insert(f.id, key.to_owned());
        }
    }

    pub(super) fn continue_order(
        &mut self,
        history: &History,
        f: &Fighter,
        q: Target,
        key: &str,
    ) -> bool {
        if self.chosen.get(&f.id).is_none_or(|k| k != key)
            || history.candidate(f) != Some(q.object.id)
        {
            return false;
        }
        self.pending.insert(f.id, key.to_owned());
        true
    }

    pub(super) fn submitted(
        &mut self,
        history: &mut History,
        t: &Turn,
        orders: &[String],
    ) -> BTreeSet<Actor> {
        let mut interrupted = BTreeSet::new();
        history.0.retain(|&id, _| {
            let Some(u) = t.ids.get(id) else { return false };
            let replaced =
                t.w.actions(u)
                    .any(|action| orders.iter().any(|o| action["id"] == *o))
                    || orders
                        .iter()
                        .any(|o| o.starts_with("r:") && o.split(':').nth(3) == Some(u.id));
            if replaced {
                interrupted.insert(id);
            }
            !replaced
        });
        for id in std::mem::take(&mut self.aiming) {
            if let Some(r) = history.0.get(&id)
                && r.seen.checked_sub(r.sent) == Some(STEP)
            {
                self.aimed.push(json!({"actor":id.0,"age":STEP,
                    "target":[r.code,r.pos.0,r.pos.1]}));
            }
        }
        for (id, key) in std::mem::take(&mut self.pending) {
            if interrupted.contains(&id) {
                self.interrupted += 1;
            } else if let Some(r) = history.0.get(&id)
                && let Some(reason) = r.reason()
            {
                self.kept.insert(
                    id,
                    (
                        key,
                        json!({"actor":id.0,"age":r.seen-r.sent,
                    "target":[r.code,r.pos.0,r.pos.1],"reason":reason}),
                    ),
                );
            }
        }
        for (id, key) in std::mem::take(&mut self.proposed) {
            if orders.contains(&key)
                && let Some(u) = t.ids.get(id)
                && let Some(a) =
                    t.w.actions(u)
                        .find(|a| a["id"] == key && a["kind"] == "attack")
                && let Some(q) = t.intel.by_id(text(a, "target"))
                && let Some(record) = Track::new(t, u, q)
            {
                history.0.insert(id, record);
            }
        }
        interrupted
    }

    pub(super) fn retained(&self, id: Actor, key: &str) -> bool {
        self.kept.get(&id).is_some_and(|(k, _)| k == key)
    }

    pub(super) fn diagnostic(&self, diag: &mut Value) {
        if !self.aimed.is_empty() {
            diag["aimingHeld"] = json!(self.aimed);
        }
        if !self.kept.is_empty() {
            diag["fireHeld"] = json!(self.kept.values().map(|(_, v)| v).collect::<Vec<_>>());
        }
        if self.interrupted > 0 {
            diag["fireInterrupted"] = json!(self.interrupted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rules::tests::compile, tracking::Registry};

    /// Test with changing public aliases every turn. A displaced building
    /// cannot be the old target, even with matching HP, owner and type.
    fn history(site: bool, frames: &[(i32, i32, i32)]) -> Vec<Option<&'static str>> {
        let book = compile("[APOC]\nSpeed=7\n[Gun]\nROF=80\n[BASE]\nArmor=heavy\nStrength=900");
        let mut registry = Registry::default();
        let mut record = None;
        let mut reasons = Vec::new();
        for (i, &(x, aim, hp)) in frames.iter().enumerate() {
            let (unit, kind) = if site {
                ("BASE", "building")
            } else {
                ("APOC", "vehicle")
            };
            let id = format!("q{i}");
            let v = json!({"frame":i*16,"tick":i,"maxOrdersPerStep":12,"rally":[10,14],
                "units":[{"id":"a","type":"APOC","health":100,"category":"vehicle","x":x,"y":14}],
                "enemies":[{"id":id,"type":unit,"category":kind,"owner":"op","health":hp,"x":aim,"y":14}],
                "actions":[{"kind":"attack","id":"hit","unit":"a","target":id}],
                "buildings":[],"neutralBuildings":[],"terrain":[],"exploredTerrain":[],"production":[]});
            let w = World::read(&v).unwrap();
            let ids = registry.advance(&w, &book);
            let map = Geography::default();
            let intel = Intel::read(&w, &book, Policy::default());
            let t = Turn {
                w: &w,
                ids: &ids,
                map: &map,
                intel: &intel,
                book: &book,
                policy: Policy::default(),
            };
            if i == 0 {
                record = Some(Track::new(&t, w.units[0], intel.by_id(&id).unwrap()).unwrap());
            } else if let Some(r) = &mut record
                && r.update(&t, ids.id(w.units[0])).is_none()
            {
                record = None;
            }
            reasons.push(record.as_ref().and_then(Track::reason));
        }
        reasons
    }

    #[test]
    fn approach_requires_progress_not_a_stuck_actor_or_a_fleeing_enemy() {
        let closing = history(
            false,
            &[
                (10, 20, 100),
                (11, 20, 100),
                (12, 20, 100),
                (13, 20, 100),
                (14, 20, 100),
                (14, 20, 100),
                (14, 20, 100),
            ],
        );
        assert_eq!(
            closing,
            [
                None,
                None,
                Some("closing"),
                Some("closing"),
                Some("entered"),
                Some("entered"),
                None
            ]
        );
        let idle = history(
            false,
            &[
                (10, 20, 100),
                (10, 19, 100),
                (10, 19, 90),
                (11, 20, 80),
                (11, 21, 70),
            ],
        );
        assert_eq!(idle, [None; 5]);
    }

    #[test]
    fn a_single_step_between_stalls_is_not_an_approach() {
        let jam = history(
            true,
            &[
                (10, 24, 100),
                (10, 24, 100),
                (11, 24, 100),
                (11, 24, 100),
                (12, 24, 100),
                (12, 24, 100),
                (13, 24, 100),
                (14, 24, 100),
                (14, 24, 100),
            ],
        );
        assert_eq!(
            jam,
            [
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some("closing"),
                None
            ]
        );
    }

    #[test]
    fn a_repair_tick_never_restarts_the_clock_or_follows_a_rebuilt_site() {
        let same = [
            (10, 15, 100),
            (10, 15, 80),
            (10, 15, 85),
            (10, 15, 85),
            (10, 15, 85),
            (10, 15, 85),
            (10, 15, 85),
            (10, 15, 85),
        ];
        let site = history(true, &same);
        assert_eq!(site[1], Some("damage"));
        assert_eq!(site[5], Some("reload"));
        assert_eq!(site[7], None);
        assert!(history(false, &same)[2..].iter().all(Option::is_none));
        let site = history(
            true,
            &[(10, 15, 100), (10, 15, 20), (10, 15, 0), (10, 16, 0)],
        );
        assert_eq!(site[2], Some("damage"));
        assert_eq!(site[3], None);
        let site = history(
            true,
            &[(10, 15, 100), (10, 15, 20), (10, 15, 100), (10, 15, 20)],
        );
        assert_eq!(site[3], None);
    }

    #[test]
    fn a_stationary_order_expires_even_under_constant_pressure() {
        let frames = (0..36)
            .map(|n| (10, 15, if n % 2 == 0 { 80 } else { 75 }))
            .collect::<Vec<_>>();
        let active = history(true, &frames);
        assert_eq!(active[31], Some("damage"));
        assert!(active[32..].iter().all(Option::is_none));
    }
}
