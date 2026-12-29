//! Scene-local evidence only. The opponent response weights are small priors
//! from visible movement and public assets, never an inferred hidden order.
use super::*;
use crate::{memory::Strategy, params::P, psychic::Host, rules::Status};
use p::{Control, EffectKind as Kind, ObjectiveKind, Track};
mod projectiles;

fn condition(s: Stats, d: Stats, o: Object, dist: i32) -> Option<Kind> {
    let slot = s.selected(&d)?;
    if slot.reload <= 0
        || slot.range <= 0
        || dist < slot.min
        || slot.damage(&d) <= 0
        || (if d.air { !slot.air } else { !slot.ground })
    {
        return None;
    }
    if s.can_parasite(&d) && !d.building && !d.air {
        return match o.category {
            "infantry" if !slot.grapple => Some(Kind::Bite),
            "vehicle" | "naval" if slot.grapple => Some(Kind::Grapple {
                elite: s.veteran >= 3,
            }),
            "vehicle" | "naval" => Some(Kind::Parasite),
            _ => None,
        };
    }
    match s.channel(&d)?.status {
        Status::Frenzy if !d.building && !d.air => Some(Kind::Frenzy),
        Status::Lift if !d.air && !d.building && o.category == "vehicle" => Some(Kind::Lift),
        Status::Erase if slot.base > 0 && d.body_known => Some(Kind::Erase),
        _ => None,
    }
}
pub(in crate::combat) fn special(s: Stats, t: Target, policy: Policy, dist: i32) -> bool {
    policy.knobs.on("planning")
        && policy.budget.algorithm == Algorithm::Asymmetric
        && t.enemy
        && ((policy.knobs.on("mind")
            && s.can_control(&t.stats)
            && s.selected(&t.stats)
                .is_some_and(|slot| (slot.min..=slot.range).contains(&dist)))
            || condition(s, t.stats, t.object, dist).is_some())
}

fn objective(book: &crate::rules::Book, s: Stats, u: Object) -> Option<ObjectiveKind> {
    if book.has_role(u.code, crate::rules::Role::Miner) {
        Some(ObjectiveKind::Miner)
    } else if !s.factory.is_empty() || book.kind(u.code) == crate::rules::Kind::Factory {
        Some(ObjectiveKind::Factory)
    } else if s.power > 0 {
        Some(ObjectiveKind::Generator)
    } else if s.building && (threat(s) > 0 || s.control_slots > 0) {
        Some(ObjectiveKind::Defense)
    } else if s.building || s.engineer || s.spy || !combatant(book, u.code) {
        Some(ObjectiveKind::Asset)
    } else {
        None
    }
}

fn weights(t: &Turn, hostiles: &[Object]) -> [u16; 4] {
    let mut w = [4u16, 4, 2, 2];
    if !t.policy.knobs.on("opponent") {
        return w;
    }
    let knowledge = &t.intel.knowledge;
    let mut seen = BTreeSet::new();
    for u in hostiles.iter().filter(|u| t.w.enemy(u.id)) {
        let owner = text(u.raw, "owner");
        if owner.is_empty() {
            continue;
        }
        if seen.insert(owner)
            && let Some(e) = knowledge.enemies.get(owner)
        {
            match e.strategy {
                Strategy::Rush => w[0] += 2,
                Strategy::MassArmor => w[1] += 2,
                Strategy::Expansion | Strategy::Technology | Strategy::Superweapon => w[2] += 1,
                Strategy::Air => w[3] += 1,
                Strategy::Unknown => {}
            }
        }
        let Some(track) = knowledge.contacts.iter().find(|c| {
            c.seen == t.w.frame
                && c.owner == owner
                && c.code == u.code
                && c.cell == u.pos
                && !c.fixed
                && c.trail.gap <= 32
        }) else {
            continue;
        };
        if let Some(last) = track.previous {
            let anchor =
                t.w.units
                    .iter()
                    .min_by_key(|o| o.pos.d(u.pos))
                    .map_or(t.w.home, |o| o.pos);
            if u.pos == last {
                w[2] += 1;
            } else if u.pos.d(anchor) > last.d(anchor) {
                w[3] += 1;
            } else if u.pos.d(anchor) < last.d(anchor) {
                w[0] += 1;
            }
        }
        if hostiles
            .iter()
            .filter(|v| v.pos.d(u.pos) <= 16 && text(v.raw, "owner") == owner)
            .take(3)
            .count()
            == 3
        {
            w[1] += 1;
        }
    }
    w.map(|n| n.min(12))
}

fn repairable(input: &Inputs, b: &Battle, j: usize) -> bool {
    let target = input.objects[j];
    if target.category != "vehicle" {
        return false;
    }
    input.objects.iter().enumerate().any(|(i, o)| {
        if i == j || (i < b.friendly) != (j < b.friendly) || o.pos.d(target.pos) > 49 {
            return false;
        }
        if j >= b.friendly
            && (!input.turn.w.enemy(o.id) || text(o.raw, "owner") != text(target.raw, "owner"))
        {
            return false;
        }
        let s = input.profiles[i];
        (s.building && s.repair) || s.primary.effect == Effect::Repair
    })
}

fn edge(i: usize, j: usize, s: Stats, d: Stats, kind: Kind) -> p::Effect {
    let slot = s.selected(&d).expect("matched conditional slot");
    let mut e = p::Effect {
        actor: i,
        target: j,
        kind,
        range: slot.range,
        reload: slot.reload.clamp(1, 10000),
        delay: 0,
        duration: 0,
        damage: 0,
    };
    match kind {
        Kind::Bite => {
            e.delay = 1;
        }
        Kind::Grapple { .. } => {
            e.delay = 70;
            e.reload = 40;
            e.damage = slot.damage(&d).clamp(1, 100000);
        }
        Kind::Parasite => {
            // The first valid host update starts the damage sequence after attach.
            e.delay = 1;
            e.damage = slot.damage(&d).clamp(1, 100000);
        }
        Kind::Lift => {
            // Hypothesis while the caster maintains the active channel.
            // No credit for a specific landing tile, crash or kill.
            e.delay = 16;
            e.duration = 128;
        }
        Kind::Frenzy => e.duration = slot.damage(&d).clamp(1, 10000),
        Kind::Erase => {
            e.damage = slot.base.min(100000);
            e.delay = s
                .channel(&d)
                .expect("erase channel")
                .updates
                .clamp(1, 10000);
        }
    }
    e
}

fn acquisition(input: &Inputs, b: &Battle, j: usize) -> Option<i32> {
    let t = input.turn;
    let u = input.objects[j];
    if !t.w.enemy(u.id)
        || input.profiles[j].building
        || !t.policy.knobs.on("opponent")
        || !t.policy.knobs.on("memory")
    {
        return None;
    }
    let mut contacts = t.intel.knowledge.contacts.iter().filter(|c| {
        c.seen == t.w.frame
            && c.cell == u.pos
            && c.code == u.code
            && c.owner == text(u.raw, "owner")
    });
    let track = contacts.next()?;
    if contacts.next().is_some() || track.trail.gap > 32 {
        return None;
    }
    let age = t.w.frame.checked_sub(track.first)?;
    if age >= 32 {
        return None;
    }
    let mut near = false;
    for (i, f) in input.slots.iter().enumerate() {
        let hit = b.hit(j, i);
        if hit.damage <= 0 || b.actors[i].pos.distance(b.actors[j].pos) > hit.range + 2 * SCALE {
            continue;
        }
        near = true;
        if t.intel.pressure(f.u.pos) > 0 || input.tasks.paths.iter().any(|p| p.threatens(f.u.pos)) {
            return None;
        }
        if let Some(&(_, Some(hp), _)) = t.ids.previous.get(&f.id)
            && f.u.hp.is_some_and(|health| health < hp)
        {
            return None;
        }
    }
    near.then_some(32 - age as i32)
}
fn turning(combat: &Combat, t: &Turn, f: &Fighter) -> bool {
    let Some(&(last, delta)) = combat.headings.get(&f.id) else {
        return false;
    };
    let Some(&(old, _, _)) = t.ids.previous.get(&f.id) else {
        return false;
    };
    if t.w.frame.checked_sub(last) != Some(16) || t.ids.elapsed != 16 || f.u.pos == old {
        return false;
    }
    let now = Cell(f.u.pos.0 - old.0, f.u.pos.1 - old.1);
    // Ignore one-cell quantization of a straight diagonal. Only reversals
    // and sharp bends can defer a speculative first shot.
    delta.0 * now.0 + delta.1 * now.1 <= 0
        && !combat
            .last
            .get(&f.id)
            .is_some_and(|k| k.fired && t.w.frame.saturating_sub(k.frame) <= 32)
}

fn drive(combat: &Combat, b: &Battle, input: &Inputs, i: usize) -> Option<p::Drive> {
    let t = input.turn;
    let u = input.objects[i];
    let s = input.profiles[i];
    if !t.policy.knobs.on("timing") || u.category != "vehicle" || s.air || s.naval || s.speed <= 0 {
        return None;
    }
    let contact = |other: Object| {
        let mut candidates = t.intel.knowledge.contacts.iter().filter(|row| {
            row.seen == t.w.frame
                && row.owner == text(other.raw, "owner")
                && row.cell == other.pos
                && row.code == other.code
                && !row.fixed
        });
        let row = candidates.next()?;
        candidates.next().is_none().then_some(row)
    };
    let mut d = p::Drive {
        actor: i,
        rot: s.rot,
        ..p::Drive::default()
    };
    let from = if let Some(f) = input.slots.get(i) {
        // The initial passive timer is known from the game clock alone. A
        // later sighting or newly inferred identity is not a birth signal.
        d.earliest = 45u32.saturating_sub(t.w.frame) as i32;
        d.latest = d.earliest;
        if t.policy.knobs.on("memory")
            && s.passive
            && s.opportunity
            && !combat.last.get(&f.id).is_some_and(|last| {
                last.kind == "attack"
                    && t.w.frame.saturating_sub(last.frame) <= 48
                    && last.contact(f.targets.iter().map(|v| v.t)).is_some()
            })
        {
            let age = f
                .targets
                .iter()
                .filter(|q| q.h.moving && q.t.enemy && q.d <= q.h.range + SCALE)
                .filter_map(|q| contact(q.t.object))
                .filter_map(|c| t.w.frame.checked_sub(c.first))
                .max();
            if let Some(age) = age {
                // A scan just missed the contact. Retain an immediate-scan
                // reply as well, unless the opening timer is still armed.
                let wait = (t.book.normal_targeting_delay + 2).min(48) as u32;
                d.latest = d.latest.max(wait.saturating_sub(age) as i32);
            }
        }
        t.ids
            .previous
            .get(&f.id)
            .filter(|_| t.ids.elapsed == 16)
            .map(|x| x.0)
    } else if i >= b.friendly && t.policy.knobs.on("memory") && t.policy.knobs.on("opponent") {
        contact(u)
            .filter(|r| r.trail.gap == 16)
            .and_then(|r| r.previous)
    } else {
        return None;
    };
    d.from = from
        .filter(|&x| x != u.pos)
        .map(point)
        .filter(|&x| x.distance(b.actors[i].pos) <= b.actors[i].speed * 16 + 2 * SCALE);
    (d.rot > 0 || d.latest > 0).then_some(d)
}

pub(super) fn evidence(combat: &Combat, b: &Battle, input: &Inputs) -> p::Context {
    let t = input.turn;
    let flags = t.policy.knobs;
    let links = &t.intel.knowledge.links;
    let mut c = p::Context {
        frame: t.w.frame,
        fire_cycles: flags.on("fire-cycles") && flags.on("formation"),
        weights: weights(t, &input.objects[b.friendly..]),
        crush_crowd_min: t.policy.knobs.get(P::CrushCrowdMin),
        crush_overload_pct: t.policy.knobs.get(P::CrushOverloadPct),
        crush_radius: t.policy.knobs.get(P::CrushCrowdRadius) * SCALE,
        doctrine: flags.on("doctrine"),
        multistep: flags.on("multistep"),
        joint: flags.on("joint"),
        adversarial: flags.on("adversarial"),
        reuse: flags.on("reuse"),
        shift: flags.on("shift"),
        adaptive: flags.on("adaptive"),
        scale: flags.on("search-scale"),
        formation: flags.on("formation") && flags.on("rotation") && flags.on("squads"),
        ..Default::default()
    };
    let mut own = Vec::with_capacity(b.friendly);
    for (i, &u) in input.objects.iter().enumerate() {
        let s = input.profiles[i];
        let friendly = i < b.friendly;
        let active = friendly || t.w.enemy(u.id);
        let host = friendly.then(|| Host::owned(t, u));
        if let Some(id) = host {
            own.push(id);
        }
        let tr = match host {
            Some(Host::Unit(id)) => Track::Own(id.0),
            None if active => Track::Contact {
                owner: text(u.raw, "owner").to_owned(),
                code: u.code.to_owned(),
            },
            _ => Track::Unknown,
        };
        c.tracks.push(tr);
        let group = input
            .slots
            .get(i)
            .and_then(|f| input.tasks.assignments.get(&f.id))
            .and_then(|a| a.group)
            .map_or(0, u64::from);
        c.squads.push(group);
        if let Some(f) = input.slots.get(i) {
            let mut order = p::Orders::default();
            if group != 0
                && flags.on("squads")
                && flags.on("formation")
                && !s.air
                && !s.naval
                && s.primary.effect == Effect::Damage
                && !s.primary.suicide
                && !input.tasks.braced.contains(&f.id)
                && let Some(job) = input.tasks.assignments.get(&f.id)
                && !matches!(
                    job.role,
                    crate::fronts::Role::Withdraw | crate::fronts::Role::Scout
                )
            {
                order.mutual_fire = flags.on("mutual-fire");
                if flags.on("squad-position") && !job.hard_trade && !job.bypass {
                    order.post = job
                        .combat_post()
                        .filter(|&p| t.map.atlas.inside(p))
                        .map(point);
                }
            }
            c.orders.push(order);
        }
        if !active {
            continue;
        }
        if flags.on("fragments")
            && let Some(fan) = refraction::profile(t.book, u.code, s, i, input.profiles)
        {
            c.fragments.push(fan);
        }
        if !friendly && let Some(delay) = acquisition(input, b, i) {
            c.acquisition.push((i, delay));
        }
        if let Some(d) = drive(combat, b, input, i) {
            c.drives.push(d);
        }
        if flags.on("timing") && s.burst_delays != [-1; 4] {
            c.burst_delays.push((i, s.burst_delays));
        }
        if let Some(f) = input.slots.get(i)
            && (turning(combat, t, f) || winding_up(combat, t, f))
        {
            c.turning.push(i);
        }
        if s.air
            || s.veteran >= 3
            || s.engineer
            || s.spy
            || s.primary.suicide
            || s.primary.spawner
            || s.primary.effect != Effect::Damage
            || s.control_slots > 0
            || s.seats > 0
            || s.building
            || host.is_some_and(|h| match h {
                Host::Unit(id) => links.reversible.contains(&id),
                Host::Site(p) => links.sites.contains(&p),
            })
        {
            c.protected.push(i);
        }
        if let Some(kind) = objective(t.book, s, u)
            && !(kind == ObjectiveKind::Miner && i < input.slots.len() && t.map.atlas.oil_only)
        {
            c.objectives.push(p::Objective { actor: i, kind });
        }
        if repairable(input, b, i) {
            c.repair.push(i);
        }
        if let Some(f) = input.slots.get(i) {
            if let Some(aim) = combat.fire.candidate(f)
                && let Some(j) = (b.friendly..b.actors.len()).find(|&j| input.objects[j].id == aim)
            {
                c.sustained.push((i, j));
            }
            if c.reuse
                && t.ids.previous.contains_key(&f.id)
                && let Some(h) = combat.previous.get(&f.id)
            {
                c.previous.push(h.clone());
            }
            if flags.on("timing") {
                for j in b.friendly..b.actors.len() {
                    let target = input.objects[j];
                    if !input.profiles[j].building
                        || !f.targets.iter().any(|v| v.t.object.id == target.id)
                    {
                        continue;
                    }
                    let Some(e) = t.intel.by_id(target.id) else {
                        continue;
                    };
                    let Some(data) = combat.calibration.estimate(t, f.id, e) else {
                        continue;
                    };
                    let Some(delay) = data.delay else { continue };
                    c.timing.push(p::Timing {
                        actor: i,
                        target: j,
                        delay,
                        earliest: data.earliest,
                        latest: data.latest,
                        samples: data.samples,
                        phase: data.phase,
                    });
                }
            }
        }
    }
    if c.joint && flags.on("squads") && flags.on("formation") && flags.on("squad-march") {
        let mut lines = BTreeMap::<_, Vec<_>>::new();
        for (i, f) in input.slots.iter().enumerate() {
            if c.squads[i] == 0
                || c.protected.contains(&i)
                || !f.stats.speed.is_positive()
                || f.stats.naval
                || input.tasks.braced.contains(&f.id)
                || input.tasks.site_defense.contains_key(&f.id)
                || !input.tasks.assignments[&f.id].advancing()
                || miners::active(t, f)
            {
                continue;
            }
            let Act::Pursue(j) = b.menus[i].scripts[0] else {
                continue;
            };
            if !t.w.enemy(input.objects[j].id)
                || !b.actors[j].mobile
                || input.profiles[j].air
                || b.hit(i, j).damage == 0
            {
                continue;
            }
            lines.entry(c.squads[i]).or_default().push((
                i,
                f.id,
                f.u,
                f.stats,
                input.objects[j].pos,
            ));
        }
        for members in lines.values().filter(|v| v.len() > 1) {
            crate::fronts::firing_line(members, &mut c.orders);
        }
    }
    // Borrow the nearest exposed file for this rollout only. Unassigned
    // pairs use a scene-local tag outside the real u32 squad namespace.
    if c.formation && t.map.atlas.oil_only {
        for (i, f) in input
            .slots
            .iter()
            .enumerate()
            .filter(|(_, f)| miners::active(t, f))
        {
            if let Some(k) = miners::relief(input, b, f) {
                if c.squads[k] == 0 {
                    c.squads[k] = (1_u64 << 32) + k as u64;
                }
                c.squads[i] = c.squads[k];
            }
        }
    }
    for (i, &s) in input.profiles.iter().enumerate() {
        let src = input.objects[i];
        let friendly = i < b.friendly;
        if !friendly && !t.w.enemy(src.id)
            || ![s.primary, s.secondary].iter().any(|p| {
                p.reload > 0
                    && p.range > 0
                    && matches!(p.effect, Effect::Control | Effect::Other | Effect::Parasite)
            })
        {
            continue;
        }
        for (j, &d) in input.profiles.iter().enumerate() {
            if i == j {
                continue;
            }
            let dst = input.objects[j];
            let same = friendly == (j < b.friendly);
            if j >= b.friendly && !t.w.enemy(dst.id) {
                continue;
            }
            let Some(slot) = s.selected(&d).filter(|p| p.range > 0 && p.reload > 0) else {
                continue;
            };
            let dist = b.actors[i].pos.distance(b.actors[j].pos);
            if s.can_control(&d) && flags.on("mind") {
                if same {
                    if !friendly || !links.associated(own[i], own[j]) {
                        continue;
                    }
                } else if friendly
                    && (links.count(own[i]) >= usize::from(s.control_slots)
                        || !(slot.min..=slot.range).contains(&dist)
                        || i < input.slots.len() && !b.menus[i].legal.contains(&Act::Pursue(j))
                        || i >= input.slots.len() && !s.passive)
                {
                    continue;
                }
                c.controls.push(Control {
                    actor: i,
                    target: j,
                    range: slot.range,
                    reload: slot.reload,
                    capacity: s.control_slots.min(MAX_ACTORS as u8),
                    limit: s.control_limit,
                });
            } else if !same && let Some(kind) = condition(s, d, dst, dist) {
                if friendly
                    && (i >= input.slots.len() || !b.menus[i].legal.contains(&Act::Pursue(j)))
                {
                    continue;
                }
                c.effects.push(edge(i, j, s, d, kind));
            }
        }
    }
    add_receivers(&mut c, b, input);
    add_spatial_evidence(&mut c, b, input);
    if flags.on("timing") {
        projectiles::add(&mut c, b, input);
        combat.cadence.add(&mut c, b, input);
    }
    c
}

fn add_receivers(c: &mut p::Context, b: &Battle, input: &Inputs) {
    let mut hosts = BTreeSet::new();
    let mut carriers = BTreeSet::new();
    for r in &c.effects {
        if r.kind == Kind::Parasite {
            hosts.insert(r.target);
            if carriers.insert(r.actor) {
                let threshold = input.profiles[r.actor].suppression;
                if threshold <= 100_000 {
                    c.suppression.push((r.actor, threshold));
                }
            }
        }
    }
    for j in hosts {
        let d = input.profiles[j];
        for (i, s) in input.profiles.iter().enumerate() {
            let h = b.hit(i, j);
            if i == j || h.damage == 0 || h.suicide {
                continue;
            }
            if let Some(slot) = s.selected(&d)
                && (1..=100_000).contains(&slot.base)
            {
                c.receivers.push(p::Receiver {
                    actor: i,
                    target: j,
                    raw: slot.base,
                    sonic: slot.sonic,
                });
            }
        }
    }
}

fn add_spatial_evidence(c: &mut p::Context, b: &Battle, input: &Inputs) {
    let t = input.turn;
    let lifted = c
        .effects
        .iter()
        .filter(|e| e.kind == Kind::Lift)
        .map(|e| e.target)
        .collect::<BTreeSet<_>>();
    let mut covered = BTreeSet::new();
    for (&u, &s) in input.objects.iter().zip(input.profiles) {
        if !s.building {
            continue;
        }
        let (w, h) = s.footprint;
        for dx in 0..w.clamp(1, 12) {
            for dy in 0..h.clamp(1, 12) {
                covered.insert(Cell(u.pos.0 + dx, u.pos.1 + dy));
            }
        }
    }
    for (i, &s) in input.profiles.iter().enumerate() {
        if s.air {
            c.flying.push(i);
        }
        if i >= b.friendly && !t.w.enemy(input.objects[i].id) {
            continue;
        }
        for &j in &lifted {
            if (i < b.friendly) == (j < b.friendly) {
                continue;
            }
            let mut air = input.profiles[j];
            air.air = true;
            let mut hit = s.hit(&air);
            if hit.damage > 0 {
                hit.no_auto = !s.passive;
                c.lift_hits.push((i, j, hit));
            }
        }
        if !b.actors[i].mobile || s.air || s.naval || s.amphibious {
            continue;
        }
        let from = input.objects[i].pos;
        for (j, o) in input.objects.iter().enumerate() {
            if (j < b.friendly) == (i < b.friendly) {
                continue;
            }
            let dx = o.pos.0 - from.0;
            let dy = o.pos.1 - from.1;
            let n = dx.abs().max(dy.abs());
            if !(2..=24).contains(&n) {
                continue;
            }
            let reach = b
                .hit(i, j)
                .range
                .max(s.selected(&input.profiles[j]).map_or(0, |p| p.range))
                .max(SCALE);
            for k in 1..n {
                let p = Cell(from.0 + dx * k / n, from.1 + dy * k / n);
                if point(p).distance(point(o.pos)) < reach {
                    break;
                }
                if covered.contains(&p) || t.map.visible(p) && !t.map.walk(p) {
                    c.blocked.push((i, j));
                    break;
                }
            }
        }
    }
}
