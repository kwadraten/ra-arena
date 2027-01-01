use super::*;
use crate::{Hit, MAX_ACTORS, MAX_FRIENDS, SCALE};

pub(super) const STEP: i32 = 16;
pub(super) const CYCLES: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Reply {
    Nearest,
    Focus,
    Hold,
    Kite,
}
impl Reply {
    pub(super) fn adverse(self) -> bool {
        matches!(self, Self::Focus | Self::Kite)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Ability {
    Control(Control),
    Special(Effect),
}
impl Ability {
    pub(super) fn range(self) -> i32 {
        match self {
            Self::Control(r) => r.range,
            Self::Special(r) => r.range,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Clock {
    pub center: i32,
    pub high: i32,
    pub phase: bool,
}

#[derive(Default, Clone, Copy)]
struct Flight {
    frames: i32,
    distance: i32,
}

/// Dense lookup only for nonempty side tables. Invalid indices and conflicting
/// effects reject the scene. Weak timing evidence silently falls back to ROF.
pub(super) struct Evidence<'a> {
    pub b: &'a Battle,
    pub c: &'a Context,
    pub n: usize,
    pub replies: Vec<(Reply, i64)>,
    pub fixed_pairs: bool,
    pub controls: u64,
    pub initial: Vec<Link>,
    pub possible: Vec<Link>,
    pub targets: [u64; MAX_ACTORS],
    pub auto: [u64; MAX_ACTORS],
    pub moving: [u64; MAX_ACTORS],
    /// Static contact permission only. Allegiance and target state can
    /// change between rollout steps and still have to be checked there.
    pub crush: [u64; MAX_ACTORS],
    // Ordinary target selection without minimum range, movement exclusions
    // or special status checks can use the simpler nearest-in-range loop.
    pub direct: u64,
    pub repair: u64,
    pub threshold: [Option<i32>; MAX_ACTORS],
    pub receivers: Vec<Option<Receiver>>,
    pub blocked: [u64; MAX_ACTORS],
    pub flying: u64,
    pub fans: [Option<&'a Fragments>; MAX_ACTORS],
    pub acquisition: [i32; MAX_ACTORS],
    pub turning: u64,
    pub drives: [Drive; MAX_ACTORS],
    pub burst_delays: [[i32; 4]; MAX_ACTORS],
    pub vehicles: u64,
    pub lifted_auto: [u64; MAX_ACTORS],
    pub lifted_moving: [u64; MAX_ACTORS],
    lifted: Vec<Hit>,
    pub assets: u64,
    pub protected: u64,
    pub squads: [u64; MAX_ACTORS],
    pub supporting: u64,
    pub objectives: [Option<ObjectiveKind>; MAX_ACTORS],
    pub cohort: [u64; MAX_ACTORS],
    /// Mobile non-controllers that can acquire each target. Regroup still
    /// checks current ownership, visibility, survival and active links.
    pub leaders: [u64; MAX_ACTORS],
    pub clocks: Vec<Option<Clock>>,
    flight: Vec<Flight>,
    pub incoming: Vec<(usize, usize, i32)>,
    edges: Vec<Option<Ability>>,
    pub upper: i64,
}
fn bit(i: usize) -> u64 {
    1u64 << i
}
fn pair(n: usize, a: usize, t: usize) -> bool {
    a < n && t < n && a != t
}
fn same(b: &Battle, a: usize, t: usize) -> bool {
    (a < b.friendly) == (t < b.friendly)
}

impl<'a> Evidence<'a> {
    pub fn new(b: &'a Battle, c: &'a Context) -> Result<Self, &'static str> {
        b.validate()?;
        let n = b.actors.len();
        if (!c.tracks.is_empty() && c.tracks.len() != n)
            || (!c.squads.is_empty() && c.squads.len() != n)
            || (!c.orders.is_empty() && c.orders.len() != b.menus.len())
            || c.orders
                .iter()
                .flat_map(|o| {
                    o.post
                        .into_iter()
                        .chain(o.line.into_iter().flat_map(|l| [l.step, l.spread]))
                })
                .any(|Point(x, y)| !(0..512 * SCALE).contains(&x) || !(0..512 * SCALE).contains(&y))
            || c.protected.len() > n
            || c.previous.len() > MAX_FRIENDS * 16
            || c.objectives.len() > n
            || c.timing.len() > n * n
            || c.flight.len() > n * n
            || c.incoming.len() > n
            || c.controls.len() > n * n
            || c.links.len() > n
            || c.effects.len() > n * n
            || c.suppression.len() > n
            || c.receivers.len() > n * n
            || c.repair.len() > n
            || c.lift_hits.len() > n * n
            || c.blocked.len() > n * n
            || c.flying.len() > n
            || c.acquisition.len() > n
            || c.turning.len() > n
            || c.drives.len() > n
            || c.burst_delays.len() > n
            || c.cadence.len() > n
            || c.fragments.len() > n
            || c.tracks.iter().any(
                |k| matches!(k,Track::Contact{owner,code} if owner.len()>128 || code.len()>128),
            )
        {
            return Err("context shape");
        }
        if c.tracks.iter().enumerate().any(|(i, t)| {
            matches!(
                (i < b.friendly, t),
                (false, Track::Own(_)) | (true, Track::Contact { .. })
            )
        }) {
            return Err("track owner");
        }
        let mut this = Self {
            b,
            c,
            n,
            replies: vec![],
            fixed_pairs: false,
            controls: 0,
            initial: Vec::new(),
            possible: Vec::new(),
            targets: [0; MAX_ACTORS],
            auto: [0; MAX_ACTORS],
            moving: [0; MAX_ACTORS],
            crush: [0; MAX_ACTORS],
            direct: bit(n) - 1,
            repair: 0,
            blocked: [0; MAX_ACTORS],
            flying: 0,
            fans: [None; MAX_ACTORS],
            acquisition: [0; MAX_ACTORS],
            turning: 0,
            drives: [Drive::default(); MAX_ACTORS],
            burst_delays: [[4; 4]; MAX_ACTORS],
            vehicles: 0,
            lifted_auto: [0; MAX_ACTORS],
            lifted_moving: [0; MAX_ACTORS],
            lifted: vec![Hit::default(); if c.lift_hits.is_empty() { 0 } else { n * n }],
            assets: 0,
            protected: 0,
            squads: [0; MAX_ACTORS],
            supporting: 0,
            upper: 0,
            objectives: [None; MAX_ACTORS],
            cohort: [0; MAX_ACTORS],
            leaders: [0; MAX_ACTORS],
            clocks: vec![None; if c.timing.is_empty() { 0 } else { n * n }],
            flight: vec![Flight::default(); if c.flight.is_empty() { 0 } else { n * n }],
            incoming: vec![],
            threshold: [None; MAX_ACTORS],
            receivers: vec![None; if c.receivers.is_empty() { 0 } else { n * n }],
            edges: vec![
                None;
                if c.effects.is_empty() && c.controls.is_empty() {
                    0
                } else {
                    n * n
                }
            ],
        };
        for &obj in &c.objectives {
            if obj.actor >= n || this.objectives[obj.actor].replace(obj.kind).is_some() {
                return Err("objective");
            }
            this.assets |= bit(obj.actor);
        }
        for &(i, frames) in &c.acquisition {
            if !(b.friendly..n).contains(&i) || !(0..=3 * STEP).contains(&frames) {
                return Err("first contact");
            }
            if b.actors[i].ready == 0 {
                this.acquisition[i] = frames;
            }
        }
        let mut tracked = 0;
        for &(i, delays) in &c.burst_delays {
            if i >= n || tracked & bit(i) != 0 || delays.iter().any(|v| !(-1..=100_000).contains(v))
            {
                return Err("burst delay");
            }
            tracked |= bit(i);
            this.burst_delays[i] = delays.map(|d| if d < 0 { 4 } else { d.max(1) });
        }
        tracked = 0;
        for &d in &c.drives {
            let i = d.actor;
            if i >= n
                || tracked & bit(i) != 0
                || !(0..=127).contains(&d.rot)
                || !(0..=3 * STEP).contains(&d.earliest)
                || !(d.earliest..=3 * STEP).contains(&d.latest)
                || d.from.is_some_and(|p| {
                    !(0..512 * SCALE).contains(&p.0)
                        || !(0..512 * SCALE).contains(&p.1)
                        || p.distance(b.actors[i].pos) > b.actors[i].speed * STEP + 2 * SCALE
                })
            {
                return Err("drive");
            }
            tracked |= bit(i);
            this.drives[i] = d;
            if i < b.menus.len() {
                this.vehicles |= bit(i);
            }
        }
        for &i in &c.turning {
            if i >= b.friendly {
                return Err("turning actor");
            }
            this.turning |= bit(i);
        }
        for &(i, j) in &c.blocked {
            if !pair(n, i, j) {
                return Err("blocked approach");
            }
            this.blocked[i] |= bit(j);
            this.direct &= !bit(i);
        }
        for &i in &c.flying {
            if i >= n {
                return Err("airborne actor");
            }
            this.flying |= bit(i);
            this.protected |= bit(i);
        }
        for &(i, j, h) in &c.lift_hits {
            if !pair(n, i, j) || !h.valid() || h.damage == 0 || this.lifted[i * n + j].damage != 0 {
                return Err("lifted hit");
            }
            this.lifted[i * n + j] = h;
            if !h.no_auto {
                this.lifted_auto[i] |= bit(j);
                if h.moving {
                    this.lifted_moving[i] |= bit(j);
                }
            }
        }
        for &i in &c.protected {
            if i >= n {
                return Err("protected actor");
            }
            this.protected |= bit(i);
        }
        if !c.squads.is_empty() {
            for (i, &squad) in c.squads.iter().take(b.menus.len()).enumerate() {
                if squad == 0 {
                    continue;
                }
                for (j, &other) in c.squads.iter().take(b.menus.len()).enumerate() {
                    if i != j && squad == other {
                        this.squads[i] |= bit(j);
                    }
                }
            }
        }
        if c.doctrine {
            for (i, t) in c.tracks.iter().enumerate().skip(b.friendly) {
                let Track::Contact { owner, .. } = t else {
                    continue;
                };
                if owner.is_empty() {
                    continue;
                }
                for (j, other) in c.tracks.iter().enumerate().skip(b.friendly) {
                    if i != j && matches!(other,Track::Contact{owner:o,..} if owner==o) {
                        this.cohort[i] |= bit(j);
                    }
                }
            }
        }
        for &i in &c.repair {
            if i >= n {
                return Err("repair target");
            }
            this.repair |= bit(i);
        }
        for &p in &c.timing {
            if !pair(n, p.actor, p.target) || p.actor >= b.menus.len() || p.target < b.friendly {
                return Err("clock target");
            }
            let a = b.actors[p.actor];
            let target = b.actors[p.target];
            let h = b.hit(p.actor, p.target);
            let d = a.pos.distance(target.pos);
            if !(0..=10000).contains(&p.earliest)
                || !(p.earliest..=10000).contains(&p.latest)
                || p.latest - p.earliest > 2 * STEP
                || p.latest == p.earliest
                || a.ready > p.latest
                || !(p.earliest..=p.latest).contains(&p.delay)
                || p.samples < if p.phase { 1 } else { 2 }
                || h.damage == 0
                || h.burst > 1
                || h.reload < 2 * STEP
                || h.suicide
                || h.splash != 0
                || target.mobile
                || target.speed != 0
                || !(h.min..=h.range).contains(&d)
            {
                continue;
            }
            let src = &mut this.clocks[p.actor * n + p.target];
            if src.is_some() {
                return Err("duplicate clock");
            }
            *src = Some(Clock {
                center: p.delay,
                high: p.latest,
                phase: p.phase,
            });
        }
        let mut assigned = 0;
        let mut subjects = 0;
        for &link in &c.links {
            let (a, j) = (link.controller, link.subject);
            if !pair(n, a, j)
                || !same(b, a, j)
                || !(0..=512 * SCALE).contains(&link.limit)
                || subjects & bit(j) != 0
                || assigned & bit(j) != 0
                || subjects & bit(a) != 0
            {
                return Err("control link");
            }
            assigned |= bit(a);
            subjects |= bit(j);
            this.initial.push(link);
        }
        let mut controller_capacity = [0; MAX_ACTORS];
        for &edge in &c.controls {
            let (a, j) = (edge.actor, edge.target);
            if !pair(n, a, j)
                || !(0..=512 * SCALE).contains(&edge.limit)
                || !(1..=128 * SCALE).contains(&edge.range)
                || !(1..=10000).contains(&edge.reload)
                || !(1..=MAX_ACTORS as u8).contains(&edge.capacity)
                || controller_capacity[a] != 0 && controller_capacity[a] != edge.capacity
            {
                return Err("control action");
            }
            controller_capacity[a] = edge.capacity;
            this.controls |= bit(a);
            if same(b, a, j) {
                if subjects & bit(j) != 0 || assigned & bit(j) != 0 || subjects & bit(a) != 0 {
                    return Err("ambiguous control link");
                }
                assigned |= bit(a);
                subjects |= bit(j);
                this.possible.push(Link {
                    controller: a,
                    subject: j,
                    limit: edge.limit,
                });
            } else {
                if this.edges[a * n + j]
                    .replace(Ability::Control(edge))
                    .is_some()
                {
                    return Err("duplicate control");
                }
            }
        }
        this.controls |= assigned;
        this.protected |= this.controls | subjects | this.assets;
        for &e in &c.effects {
            let (a, j) = (e.actor, e.target);
            if !pair(n, a, j)
                || same(b, a, j)
                || !(1..=128 * SCALE).contains(&e.range)
                || !(1..=10000).contains(&e.reload)
                || !(0..=10000).contains(&e.delay)
                || !(0..=10000).contains(&e.duration)
                || !(0..=100_000).contains(&e.damage)
                || (matches!(e.kind, EffectKind::Parasite | EffectKind::Grapple { .. })
                    && e.damage == 0)
                || (matches!(e.kind, EffectKind::Lift | EffectKind::Frenzy) && e.duration == 0)
                || (e.kind == EffectKind::Erase && e.delay == 0 && e.damage == 0)
                || this.edges[a * n + j].replace(Ability::Special(e)).is_some()
            {
                return Err("effect");
            }
            this.protected |= bit(a);
        }
        for &(i, threshold) in &c.suppression {
            if i >= n
                || !(0..=100_000).contains(&threshold)
                || this.threshold[i].replace(threshold).is_some()
                || !c
                    .effects
                    .iter()
                    .any(|s| s.actor == i && s.kind == EffectKind::Parasite)
            {
                return Err("suppression");
            }
        }
        for &row in &c.receivers {
            let (i, j) = (row.actor, row.target);
            if !pair(n, i, j)
                || !(1..=100_000).contains(&row.raw)
                || b.hit(i, j).damage <= 0
                || b.hit(i, j).suicide
                || this.receivers[i * n + j].replace(row).is_some()
            {
                return Err("receiver");
            }
        }
        this.projectiles()?;
        for row in &c.fragments {
            if !row.valid(n)
                || this.fans[row.actor].replace(row).is_some()
                || (0..n).any(|j| {
                    row.trigger & bit(j) != 0 && {
                        let h = b.hit(row.actor, j);
                        h.damage <= 0 || h.suicide
                    }
                })
            {
                return Err("fragment rows");
            }
        }
        this.cadence()?;
        for (i, a) in b.actors.iter().enumerate() {
            // Each body can be damaged, die and change hands once in the
            // terminal valuation. Leave room for bounded progress and tempo.
            this.upper += i64::from(a.value) * 270 + i64::from(a.threat) * 10 + 4000;
            let can_lead = c.doctrine && a.mobile && a.speed > 0 && !this.controller(i);
            for j in 0..n {
                if i == j {
                    continue;
                }
                if b.can_crush(i, j) {
                    this.crush[i] |= bit(j);
                }
                let h = b.hit(i, j);
                if h.suicide {
                    this.protected |= bit(i);
                }
                let ability = this.ability(i, j);
                if h.min > 0 || ability.is_some() {
                    this.direct &= !bit(i);
                }
                if h.triggers() || ability.is_some() {
                    this.targets[i] |= bit(j);
                    if !h.no_auto && h.triggers() || (i >= b.menus.len() && ability.is_some()) {
                        this.auto[i] |= bit(j);
                        if can_lead {
                            this.leaders[j] |= bit(i);
                        }
                        if h.moving && ability.is_none() {
                            this.moving[i] |= bit(j);
                        }
                    }
                }
            }
        }
        this.models()?;
        this.supporting = cohesion::supporting(&this);
        Ok(this)
    }

    fn cadence(&self) -> Result<(), &'static str> {
        let mut seen = 0;
        for &row in &self.c.cadence {
            let (i, ready) = match row {
                Cadence::Ordered { actor: i, ready } => {
                    if i >= self.b.menus.len() {
                        return Err("own cadence");
                    }
                    (i, ready)
                }
                Cadence::Damage {
                    actor: i,
                    target: j,
                    ready,
                }
                | Cadence::Aiming {
                    actor: i,
                    target: j,
                    ready,
                    ..
                } => {
                    if !(self.b.friendly..self.n).contains(&i)
                        || j >= self.b.friendly
                        || self.incoming.iter().any(|&(a, _, _)| a == i)
                        || self.ability(i, j).is_some()
                    {
                        return Err("hostile cadence");
                    }
                    let h = self.b.hit(i, j);
                    if h.damage <= 0
                        || h.suicide
                        || h.burst > 1
                        || h.reload < 32
                        || h.splash > SCALE / 2
                        || ready > h.reload
                    {
                        return Err("cadence slot");
                    }
                    if let Cadence::Aiming { remaining, .. } = row
                        && (!(1..=48).contains(&remaining)
                            || remaining > ready
                            || self.flight(i, j, h.range) == 0)
                    {
                        return Err("unobserved arrival");
                    }
                    (i, ready)
                }
            };
            if !(1..=128).contains(&ready) || seen & bit(i) != 0 {
                return Err("cadence");
            }
            seen |= bit(i);
        }
        Ok(())
    }
    fn projectiles(&mut self) -> Result<(), &'static str> {
        for &(i, j, frames) in &self.c.flight {
            if !pair(self.n, i, j) || !(1..=8 * STEP).contains(&frames) {
                return Err("flight");
            }
            let h = self.b.hit(i, j);
            if h.damage == 0 || h.suicide || self.ability(i, j).is_some() {
                continue;
            }
            let distance = self.b.actors[i].pos.distance(self.b.actors[j].pos);
            let slot = &mut self.flight[i * self.n + j];
            if slot.frames != 0 {
                return Err("duplicate flight");
            }
            *slot = Flight { frames, distance };
        }
        let mut seen = 0;
        for &(i, j, frames) in &self.c.incoming {
            if !(self.b.friendly..self.n).contains(&i)
                || j >= self.b.friendly
                || !(1..=3 * STEP).contains(&frames)
                || seen & bit(i) != 0
            {
                return Err("incoming");
            }
            seen |= bit(i);
            let h = self.b.hit(i, j);
            if h.damage == 0
                || h.suicide
                || h.burst > 1
                || h.reload < 2 * STEP
                || self.ability(i, j).is_some()
            {
                continue;
            }
            self.incoming.push((i, j, frames));
        }
        Ok(())
    }

    pub fn flight(&self, i: usize, j: usize, d: i32) -> i32 {
        let Some(f) = self.flight.get(i * self.n + j) else {
            return 0;
        };
        if f.frames == 0 || f.distance == 0 {
            return f.frames;
        }
        ((f.frames * d + f.distance - 1) / f.distance).clamp(1, 8 * STEP)
    }

    fn models(&mut self) -> Result<(), &'static str> {
        let prior = if self.c.adversarial {
            self.c.weights
        } else {
            [1, 1, 0, 0]
        };
        if prior == [0; 4] {
            return Err("empty behavior mixture");
        }
        let hostile_can_reply = (self.b.friendly..self.n).any(|i| self.auto[i] != 0);
        let mut values = prior;
        // Strength of evidence is immaterial only when every response is
        // provably identical, including the timing and release assumptions.
        if !hostile_can_reply
            && self.edges.is_empty()
            && self.clocks.is_empty()
            && self.flight.is_empty()
            && self.incoming.is_empty()
            && self.turning == 0
            && self.c.drives.is_empty()
            && self.c.burst_delays.is_empty()
            && self.c.cadence.is_empty()
            && self.initial.is_empty()
            && self.possible.is_empty()
        {
            values = [1, 0, 0, 0];
        }
        for (m, v) in [Reply::Nearest, Reply::Focus, Reply::Hold, Reply::Kite]
            .into_iter()
            .zip(values)
        {
            if v > 0 {
                self.replies.push((m, i64::from(v)));
            }
        }
        // With no change of side or status, an immobile unarmed opponent
        // cannot acquire an order or evade a moving shot. Only adverse()
        // still distinguishes reload, flight, scan and turning hypotheses.
        // Damage and Aiming cadence require an armed opponent by validation.
        self.fixed_pairs = self.replies.len() == 4
            && self.edges.is_empty()
            && self.controls == 0
            && (self.b.friendly..self.n).all(|i| {
                let a = self.b.actors[i];
                !a.mobile && a.speed == 0 && self.targets[i] == 0 && self.crush[i] == 0
            });
        Ok(())
    }

    #[inline]
    pub fn ability(&self, i: usize, j: usize) -> Option<Ability> {
        if self.edges.is_empty() {
            None
        } else {
            self.edges[i * self.n + j]
        }
    }
    pub fn clock(&self, i: usize, j: usize) -> Option<Clock> {
        if self.clocks.is_empty() {
            None
        } else {
            self.clocks[i * self.n + j]
        }
    }
    pub fn raised(&self, i: usize, j: usize) -> Hit {
        self.lifted.get(i * self.n + j).copied().unwrap_or_default()
    }
    pub fn controller(&self, i: usize) -> bool {
        self.controls & bit(i) != 0
    }
    pub fn reach(&self, i: usize, j: usize, h: Hit) -> i32 {
        self.ability(i, j).map_or(h.range, Ability::range)
    }
}
