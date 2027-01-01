use super::*;
pub(super) fn weapon(c: &Config, n: &str) -> Weapon {
    let r = &c.rules;
    let mut w = Weapon {
        verses: vec![],
        aa: false,
        ag: false,
        power: 0,
        range: 0,
        rof: 0,
    };
    for name in ["Primary", "Secondary", "Weapon1", "Weapon2"] {
        let wep = get(r, n, name);
        if wep.is_empty() || wep == "none" {
            continue;
        }
        let projectile = get(r, wep, "Projectile");
        if w.verses.is_empty() {
            w.verses = get(r, get(r, wep, "Warhead"), "Verses")
                .split(',')
                .map(|s| {
                    s.trim()
                        .trim_end_matches('%')
                        .parse::<f64>()
                        .unwrap_or(100.)
                        / 100.
                })
                .collect();
        }
        w.aa |= yes(get(r, projectile, "AA"));
        w.ag |= !matches!(get(r, projectile, "AG"), "no" | "false");
        w.power = w.power.max(number(get(r, wep, "Damage")) as i32);
        w.rof = w.rof.max(number(get(r, wep, "ROF")) as i32);
        w.range = w.range.max(number(get(r, wep, "Range")).round() as i32);
    }
    w
}

pub(super) fn can_hit(w: &World, o: &Object, e: &Object) -> bool {
    let n = w.behavior(w.name(o));
    let victim = w.behavior(w.name(e));
    let gun = &w.weapons[&o.pointer_technotypeclass];
    if matches!(
        victim,
        "V3ROCKET" | "DMISL" | "CMISL" | "HORNET" | "ASW" | "DREAD"
    ) && e.airborne
        && !gun.aa
    {
        return false;
    }
    let parked = n == "TELE" && e.object_type == 2 && fire::target_domain(e) == 1;
    if (e.airborne || e.movement_domain == 3 && !e.deployed && !parked) && !gun.aa
        || !e.airborne && !gun.ag && !matches!(n, "TELE" | "MIND" | "YURI" | "YURIPR" | "YAPSYT")
    {
        return false;
    }
    if matches!(victim, "SUB" | "BSUB" | "SQD" | "DLPH")
        && e.cloak_state != 0
        && !matches!(n, "DEST" | "SUB" | "SQD" | "DLPH" | "YHVR")
    {
        return false;
    }
    if matches!(n, "DOG" | "ADOG" | "VIRUS" | "SNIPE") && e.object_type != 15 {
        return false;
    }
    if matches!(n, "MIND" | "YURI" | "YURIPR" | "YAPSYT")
        && (e.immune_psionics || e.object_type == 6 || e.mind_controlled)
    {
        return false;
    }
    if n == "TELE" && e.object_type == 15
        || n == "DRON" && (e.object_type == 6 || e.airborne || e.parasite_eating_me != 0)
    {
        return false;
    }
    if n == "SQD" && e.movement_domain != 2
        || n == "SUB" && e.movement_domain != 2 && !w.types[&e.pointer_technotypeclass].naval
    {
        return false;
    }
    if w.catalog.armor.len()>11||w.catalog.has_versus{
        return !w.eligible(o,e).is_empty()
    }
    if gun
        .verses
        .get(w.types[&e.pointer_technotypeclass].armor_type as usize)
        == Some(&0.)
        && !matches!(n, "HTK" | "YTNK" | "FV" | "DESO" | "TELE")
    {
        return false;
    }
    true
}
pub(super) fn moving(id: i32, o: &Object, p: Pos, w: &World) -> Order {
    let code = if o.object_type == 15 && w.name(o) != "JUMPJET" {
        2
    } else {
        0x77
    };
    Order::unit(id, o, code).pos(p.0 * 256 + 128, p.1 * 256 + 128)
}
pub(super) fn entry(id: i32, v: &View, o: &Object, b: &Object) -> Order {
    let (x, y) = point(b);
    let s = v.w.size(b.pointer_technotypeclass);
    let p = (x - 1..=x + s.w)
        .flat_map(|a| (y - 1..=y + s.h).map(move |y| (a, y)))
        .filter(|&p| v.w.nav.valid(p, false) && !v.snap.occupied.contains(&p))
        .min_by_key(|&p| dist(p, point(o)))
        .unwrap_or((x, y));
    Order::unit(id, o, 7)
        .aim(b)
        .pos(p.0 * 256 + 128, p.1 * 256 + 128)
}
impl Brain {
    pub(super) fn issue(&mut self, v: &View, p: &mut Plan, o: &Object, q: Order, refresh: u32) {
        if !self.due(7, o.pointer_self, v.f) {
            return;
        }
        if let Some(&(prev, at)) = self.last.get(&o.pointer_self) {
            if prev.heap == o.unique_id
                && matches!(q.kind, 119 | 2)
                && matches!(prev.kind, 119 | 2)
                && v.f < at + refresh
                && o.current_mission == 2
            {
                if let Some(dest) = o.destination {
                    let current = (dest.x / 256, dest.y / 256);
                    let requested = (q.x / 256, q.y / 256);
                    let here = point(o);
                    let a = (current.0 - here.0, current.1 - here.1);
                    let b = (requested.0 - here.0, requested.1 - here.1);
                    let dot = (a.0 * b.0 + a.1 * b.1) as f64;
                    let mag = (dist(here, current) as f64 * dist(here, requested) as f64).sqrt();
                    if (dist(requested, current) <= 25 && dist(requested, here) > 4)
                        || (dot > 0.87 * mag
                            && dist(here, current) >= 16
                            && dist(here, requested) >= 9)
                    {
                        return;
                    }
                }
            }
            if prev.heap == o.unique_id
                && v.f < at + refresh
                && prev.kind == q.kind
                && prev.target == q.target
                && prev.flag == q.flag
                && (prev.x - q.x).abs() <= 512
                && (prev.y - q.y).abs() <= 512
            {
                return;
            }
            if v.f < at + 5 && prev.heap == o.unique_id {
                return;
            }
            if q.target != 0
                && prev.target != 0
                && v.f < at + 15
                && prev.heap == o.unique_id
                && v.snap.index.get(&prev.target).is_some_and(|e| {
                    live(e) && e.unique_id == prev.flag && dist(point(o), point(e)) <= 100
                })
            {
                return;
            }
        }
        p.orders.push(q);
    }
    fn reserved_unit(&self, w: &World, f: u32, o: &Object) -> bool {
        self.reaction.owns(o) || self.external.contains_key(&(o.pointer_self, o.unique_id))
            || self.operations.claimed(o, f) || w.mcv(w.name(o))
    }
    pub(crate) fn scout_available(&self, s: &Snap, o: &Object) -> bool {
        live(o) && !o.deployed && !fire::order_locked(s, o) && !self.exits.claimed(o)
            && !self.reserved_unit(s.w, s.s.current_frame, o)
    }
    pub(super) fn tactics(&mut self, v: &View, p: &mut Plan,registered:&[u32]) {
        let w = v.w;
        let cfg = &v.books.cfg.tactical;
        if !self.due(15, 0, v.f) {
            return;
        }
        self.timers.insert((15, 0), v.f + 3);
        if !yes(get(cfg, "Maneuver", "Enabled")) {
            return;
        }
        if !v.snap.troops.ready(v.f)||v.w.listener.issue.is_some(){return}
        self.reaction.combat_refresh=Some(v.f);
        let team=v.snap.allies.cohort(v.snap.s,v.h).into_iter().filter(|x|registered.contains(x)).collect::<Vec<_>>();
        if team.len()>1{p.peers=team;}
        let born=self.deliveries.emerging(v);
        self.exits.inspect_arrivals(v,p,&self.external,&self.operations,&born);
        for o in &v.own {if self.exits.claimed(o){p.cancel_moves.push(o.pointer_self);}}
        p.reserved=v.own.iter().filter(|o|self.reserved_unit(w,v.f,o))
            .map(|o|o.pointer_self).collect();
        p.reserved.extend(p.orders.iter().filter(|q|q.op==7).map(|q|q.actor));
        if let Some(ScoutTask::Move {actor, serial, goal, urgent}) = v.snap.scout {
            if let Some(&u) = v.snap.index.get(&actor).filter(|o| o.unique_id == serial
                && o.pointer_house == v.h.self_ && self.scout_available(v.snap, o)
                && !p.reserved.contains(&actor) && !p.legs.iter().any(|l| l.order.actor == actor)) {
                p.reserved.insert(actor);
                p.cancel_moves.push(actor);
                // Keep a stationary observer reserved while the yard is placed.
                if point(u)!=goal {
                    self.issue(v, p, u, moving(self.id, u, goal, w), if urgent { 8 } else { 64 });
                }
            }
        }
        if !p.peers.is_empty(){return}
        self.director.jobs=self.expansion.escort_jobs(v.snap,v.h.self_);
        match self.director.start(v,&[v.h.self_],&p.reserved,&self.air_goals(),&self.exits,&p.legs){
            Ok(commands)=>{
                if self.director.waiting(){p.resumed=true;p.maneuver=Some(commands);return}
                p.cancel_moves.extend(commands.owned.iter().copied());
                p.legs.clear();
                p.maneuver=Some(commands);
            }
            Err(e)=>p.maneuver_error=Some(format!("{e:#}")),
        }
        // The complete maneuver planner owns all ordinary roles. A skipped
        // command (including an explicit NONE policy) must remain skipped.
    }
}
