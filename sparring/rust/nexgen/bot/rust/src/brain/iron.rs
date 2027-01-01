//! Iron Curtain teams retain the identity given to each factory request.
//! A rally is a movement target. Only the survivors' current cells authorize
//! a launch, including during refreshes between special-task ticks.
use super::*;
use crate::brain::{
    fire::target_domain,
    task_book::{self, Book, Stage, State, Task as Team},
};
use task_motion::threats;

const STENCIL: f64 = 1.5 * std::f64::consts::SQRT_2;
fn queued(task: &Team) -> bool {
    task.requests
        .iter()
        .any(|r| matches!(r.state, State::Waiting | State::Ordered | State::Producing))
}
fn belongs(task: &Team, u: &Object) -> bool {
    task.requests
        .iter()
        .any(|r| r.unit == Some(id(u)) && !r.terminal())
}
fn center(us: &[&Object]) -> Option<Pos> {
    let (mut a, mut b) = ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
    for u in us {
        let p = point(u);
        a.0 = a.0.min(p.0);
        a.1 = a.1.min(p.1);
        b.0 = b.0.max(p.0);
        b.1 = b.1.max(p.1);
    }
    (!us.is_empty() && b.0 - a.0 <= 2 && b.1 - a.1 <= 2)
        .then(|| mid(((b.0 + a.0).div_euclid(2), (b.1 + a.1).div_euclid(2))))
}
fn clearance(p: Pos, circles: &[Circle]) -> f64 {
    circles
        .iter()
        .map(|&(o, r)| gap(p, o) - r)
        .fold(f64::INFINITY, f64::min)
}
fn escape(p: Pos, circles: &[Circle], initial: f64) -> Vec<Circle> {
    circles
        .iter()
        .map(|&(o, r)| {
            (
                o,
                if initial < 0. && gap(p, o) < r {
                    (r + initial).max(0.)
                } else {
                    r
                },
            )
        })
        .collect()
}
fn stencil(p: Pos) -> impl Iterator<Item = Pos> {
    (-1..=1).flat_map(move |x| (-1..=1).map(move |y| (p.0 + x * 256, p.1 + y * 256)))
}
fn slots(units: &[&Object], goal: Pos) -> HashMap<Ptr, Pos> {
    let mut candidates = units
        .iter()
        .flat_map(|u| stencil(goal).map(move |p| (gap(raw(u), p).to_bits(), u.pointer_self, p)))
        .collect::<Vec<_>>();
    candidates.sort_unstable();
    let mut claimed = HashSet::new();
    let mut result = HashMap::new();
    for (_, ptr, p) in candidates {
        if !result.contains_key(&ptr) && claimed.insert(p) {
            result.insert(ptr, p);
        }
    }
    result
}
fn circle(o: Pos, angle: f64, radius: f64) -> Pos {
    mid(cell((
        (o.0 as f64 + angle.cos() * radius * 256.) as i32,
        (o.1 as f64 + angle.sin() * radius * 256.) as i32,
    )))
}
fn rally(
    v: &View,
    us: &[&Object],
    target: Pos,
    risks: &[Circle],
    stand: f64,
    previous: Option<Pos>,
) -> Option<Pos> {
    let lead = us[0];
    let domain = march::domain(v, lead);
    let limit = stand + number_setting(v, "RetreatDistance", 8.);
    let ok = |p| {
        clearance(p, risks) >= STENCIL && stencil(p).all(|q| march::allowed(v, cell(q), domain))
    };
    if let Some(p) = previous.filter(|&p| gap(p, target) <= limit && ok(p)) {
        return Some(p);
    }
    let n = us.len() as f64;
    let origin = (
        us.iter().map(|u| raw(u).0 as f64).sum::<f64>() / n,
        us.iter().map(|u| raw(u).1 as f64).sum::<f64>() / n,
    );
    let anchor = v
        .own
        .iter()
        .filter(|b| b.object_type == 6)
        .min_by_key(|b| d(origin, raw(b)).to_bits())
        .map_or(origin, |b| vector(raw(b)));
    let dx = anchor.0 - target.0 as f64;
    let dy = anchor.1 - target.1 as f64;
    let bearing = dy.atan2(dx);
    let len = dx.hypot(dy);
    let ideal = if len < 1. {
        vector(target)
    } else {
        (
            target.0 as f64 + dx / len * stand * 256.,
            target.1 as f64 + dy / len * stand * 256.,
        )
    };
    let mut opts = BTreeSet::from([mid(cell((origin.0 as i32, origin.1 as i32)))]);
    for radius in [stand, limit] {
        for j in 0..16 {
            opts.insert(circle(target, bearing + j as f64 * PI / 8., radius));
        }
    }
    let mut opts = opts
        .into_iter()
        .filter(|&p| gap(p, target) <= limit + 0.5 && ok(p))
        .collect::<Vec<_>>();
    opts.sort_by_key(|&p| {
        (
            (d(ideal, p) + 0.65 * d(origin, p) + (gap(p, target) - stand).abs()).to_bits(),
            p,
        )
    });
    opts.into_iter()
        .find(|&p| march::distance(v, lead, p, 0., f64::INFINITY).is_finite())
}
pub(super) fn attack(v: &View, us: &[&Object], groups: &[Vec<&Object>], io: &mut impl Native, reason: &str) {
    let Some(lead) = us.first() else { return };
    let reaches =
        |u: &Object, e: &Object| march::distance(v, u, raw(e), 1., f64::INFINITY).is_finite();
    let Some(hosts) = groups
        .iter()
        .map(|g| {
            g.iter()
                .copied()
                .filter(|e| reaches(lead, e))
                .collect::<Vec<_>>()
        })
        .filter(|g| !g.is_empty())
        .min_by_key(|g| {
            (
                Reverse(g.len()),
                g.iter().map(|e| gap(raw(lead), raw(e)).to_bits()).min(),
            )
        })
    else {
        return;
    };
    let mut taken = HashMap::<Ptr, usize>::new();
    for &u in us {
        let mut options = hosts.clone();
        options.sort_by_key(|e| {
            (
                taken.get(&e.pointer_self).copied().unwrap_or_default(),
                e.pointer_self != u.target_object,
                gap(raw(u), raw(e)).to_bits(),
                e.pointer_self,
            )
        });
        if let Some(e) = options.into_iter().find(|e| reaches(u, e)) {
            if u.target_object == e.pointer_self && u.current_mission == 1
                || io.write(Order::unit(v.h.array_index, u, 0x78).aim(e), reason)
            {
                *taken.entry(e.pointer_self).or_default() += 1;
            }
        }
    }
}
pub(super) fn block_trees(s: &mut Snap) {
    // Only this task's navigation treats trees like building footprints.
    // Both detours and distance fields must see the same blocked cells.
    let (footprint,blocked)=match s.combat_grid.as_deref_mut(){
        Some((points,mask))=>(points,mask),
        None=>(&mut s.occupied,&mut s.blocked),
    };
    for &p in &s.w.trees{
        if footprint.insert(p){
            if let Some(&i)=s.w.nav.idx.get(&p){blocked.push(i);}
        }
    }
}
#[cfg(test)]
#[test]
fn local_tree_blocks_match_and_refresh(){
    use crate::brain::directions::tests::replay_setup;
    let Some((mut w,_))=replay_setup()else{return};
    let tree=w.nav.cells[0];let building=w.nav.cells[1];
    let outside=(-1,-1);
    w.trees=[tree,building,outside].into_iter().collect();
    let intel=crate::special::Intel::default();let s=GameState::default();
    let base=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    for separate in [false,true]{
        let mut local=base.combat_snapshot(&s);
        local.occupied.insert(building);local.blocked.push(1);
        if separate{local.combat_grid=Some(Box::new((local.occupied.clone(),local.blocked.clone())));}
        block_trees(&mut local);block_trees(&mut local);
        assert!(local.footprint().contains(&outside));
        assert_eq!(local.obstacles(),&[1,0]);
        if separate{assert_eq!(local.blocked,&[1]);assert!(!local.occupied.contains(&tree));}
        assert!(base.obstacles().is_empty()&&base.footprint().is_empty());
    }
}
fn clear(v: &View, u: &Object, p: Pos) -> bool {
    march::direct_to(v, u, vector(p), None) && Exposure::new(v, u).rad_segment(raw(u), p)
}
fn probe(u: &Object, p: Pos, limit: f64) -> ManeuverProbe {
    ManeuverProbe {
        unit: u.pointer_self,
        unique_id: u.unique_id,
        owner: u.pointer_house,
        goal: Some(xy(p)),
        max_cells: limit,
        ..Default::default()
    }
}

fn evade_options(
    v: &View,
    u: &Object,
    circles: &[Circle],
    goal: Option<Pos>,
) -> Vec<ManeuverProbe> {
    let a = raw(u);
    let near = circles
        .iter()
        .copied()
        .filter(|&(p, r)| gap(a, p) <= r + 10.)
        .collect::<Vec<_>>();
    let initial = clearance(a, &near);
    if initial > 1. {
        return vec![];
    }
    let relaxed = escape(a, &near, initial);
    let mut rows = HashMap::new();
    let exposure = Exposure::new(v, u);
    for n in 0..16 {
        for reach in [7., 4., 2.] {
            let p = circle(a, n as f64 * PI / 8., reach);
            let gain = clearance(p, &near) - initial;
            if rows.contains_key(&p) || gain <= 0.1 {
                continue;
            }
            let strict = safe(a, p, &near);
            if !strict && !safe(a, p, &relaxed) {
                continue;
            }
            if march::direct_to(v, u, vector(p), None) && exposure.rad_segment(a, p) {
                let advance = goal.map_or(0., |g| gap(a, g) - gap(p, g));
                rows.insert(p, (!strict, -gain.min(5.) - 0.8 * advance));
            }
        }
    }
    let mut rows = rows.into_iter().collect::<Vec<_>>();
    rows.sort_by(|(p, (a, x)), (q, (b, y))| {
        a.cmp(b).then_with(|| x.total_cmp(y)).then_with(|| p.cmp(q))
    });
    rows.into_iter()
        .take(6)
        .map(|(p, _)| probe(u, p, 16.))
        .collect()
}
fn validate_escape(
    v: &View,
    u: &Object,
    r: &ManeuverProbe,
    circles: &[Circle],
    io: &mut impl Native,
) -> bool {
    let Some(way) = r.waypoint else { return false };
    let p = (way.x, way.y);
    let a = raw(u);
    let before = clearance(a, circles);
    if before > 1. || clearance(p, circles) <= before {
        return false;
    }
    let allowed = escape(a, circles, before);
    if r.distance_cells > gap(a, p) + 0.85 || !safe(a, p, &allowed) || !clear(v, u, p) {
        return false;
    }
    let dest = contact::move_to(u);
    if u.current_mission == 2
        && u.destination.is_some()
        && gap(dest, p) < 1.
        && safe(a, dest, &allowed)
    {
        return true;
    }
    io.write(
        Order::unit(v.h.array_index, u, 0x77).pos(p.0, p.1),
        "iron evade",
    )
}
fn evade(
    v: &View,
    free: &[&Object],
    risks: &HashMap<Ptr, Vec<Circle>>,
    goal: Option<Pos>,
    io: &mut impl Native,
) -> Result<HashSet<Ptr>> {
    let mut moved = HashSet::new();
    let probes = free
        .iter()
        .flat_map(|u| evade_options(v, u, &risks[&u.pointer_self], goal))
        .collect::<Vec<_>>();
    if probes.is_empty() {
        return Ok(moved);
    }
    let q = ManeuverQuery {
        probes,
        ..Default::default()
    };
    let reply = io.query(q.clone())?;
    dispatch::validate(&q, &reply)?;
    let latest = io.refreshed(reply.frame)?.filter(|s| s.current_frame > v.f);
    let snap;
    let refreshed;
    let view = if let Some(s) = latest.as_ref() {
        anyhow::ensure!(
            s.economy_session_id == v.snap.s.economy_session_id,
            "new game during iron evasion"
        );
        let Some(h) = s
            .houses
            .iter()
            .find(|h| h.self_ == v.h.self_ && !h.defeated)
        else {
            return Ok(moved);
        };
        snap = {
            let mut snap = v.snap.combat_snapshot(s);
            block_trees(&mut snap);
            snap
        };
        refreshed = View::build(&snap, h);
        &refreshed
    } else {
        v
    };
    let mut revised = HashMap::new();
    for r in &reply.probes {
        if moved.contains(&r.unit) || !r.valid || !r.reachable {
            continue;
        }
        let Some(u) = task_book::lookup(view, (r.unit, r.unique_id))
            .filter(|o| o.pointer_house == v.h.self_ && live(o)&&!crate::brain::fire::order_locked(view.snap,o))
        else {
            continue;
        };
        let circles = if latest.is_some() {
            &*revised.entry(r.unit).or_insert_with(|| threats(view, u))
        } else {
            &risks[&r.unit]
        };
        if validate_escape(view, u, r, circles, io) {
            moved.insert(r.unit);
        }
    }
    Ok(moved)
}
fn assembly_candidates(
    v: &View,
    u: &Object,
    goal: Pos,
    stop: f64,
    circles: &[Circle],
    planned: Option<&[Pos]>,
    blocked: Option<&HashSet<Pos>>,
) -> Vec<ManeuverProbe> {
    let a = raw(u);
    let empty = HashSet::new();
    let path = if let Some(p)=planned {Some(p.to_vec())} else if circles
        .iter()
        .any(|&(o, r)| gap(a, o) >= r && gap(goal, o) + stop + 0.5 < r)
    {
        None
    } else {
        march::detour(
            v,
            u,
            goal,
            stop,
            &empty,
            &[],
            None,
            4096,
            f64::INFINITY,
            |x, y| safe(x, y, circles),
        )
    };
    let path = match path {
        Some(p) if !p.is_empty() => p,
        _ if !circles.is_empty() => march::detour(
            v,
            u,
            goal,
            stop,
            &empty,
            &[],
            None,
            4096,
            f64::INFINITY,
            |_, _| true,
        )
        .unwrap_or_default(),
        _ => return vec![],
    };
    let exposure = Exposure::new(v, u);
    let n = path
        .iter()
        .take(12)
        .take_while(|&&p| {
            safe(a, p, circles)
                && (circles.is_empty() || gap(a, p) <= 8.)
                && march::direct_to(v, u, vector(p), blocked)
                && exposure.rad_segment(a, p)
        })
        .count();
    if n == 0 {
        return vec![];
    }
    let mut points = vec![path[n - 1]];
    if !circles.is_empty() {
        for p in [path[n / 2], path[0]] {
            if !points.contains(&p) {
                points.push(p);
            }
        }
    }
    points.into_iter().map(|p| probe(u, p, 32.)).collect()
}
impl Reaction {
    fn assemble(
        &mut self,
        v: &View,
        u: &Object,
        slot: Pos,
        stop: f64,
        circles: &[Circle],
        io: &mut impl Native,
    ) -> Result<bool> {
        self.safe_task_move(v,u,slot,stop,circles,None,"iron assembly",io)
    }
    pub(super) fn safe_task_move(&mut self,v:&View,u:&Object,slot:Pos,stop:f64,circles:&[Circle],
        planned:Option<&[Pos]>,why:&'static str,io:&mut impl Native)->Result<bool>{
        let mode=if why=="approach C4"{raid::Check::Rider(None)}else{raid::Check::Normal};
        self.checked_move(v,u,slot,stop,circles,planned,why,mode,io)
    }
    pub(super) fn checked_move(&mut self,v:&View,u:&Object,slot:Pos,stop:f64,circles:&[Circle],
        planned:Option<&[Pos]>,why:&'static str,check:raid::Check,io:&mut impl Native)->Result<bool>{
        self.checked_leg(v,u,slot,stop,circles,planned,why,check,io,None)
    }
    pub(super) fn checked_leg(&mut self,v:&View,u:&Object,slot:Pos,stop:f64,circles:&[Circle],
        planned:Option<&[Pos]>,why:&'static str,check:raid::Check,io:&mut impl Native,mut leg:Option<&mut raid::Passage>)->Result<bool>{
        let key = id(u);
        if crate::brain::fire::order_locked(v.snap,u){return Ok(false)}
        #[cfg(test)]
        if why=="allied raid"&&planned.is_some(){io.observe(serde_json::json!({"planned_raid":planned}));}
        let blocked = leg.as_ref().map(|a| &a.blocked).filter(|set|!set.is_empty());
        let recheck=!circles.is_empty()||matches!(check,raid::Check::Drive)||blocked.is_some();
        // A changed snapshot ends this loaded approach without trying a
        // feint from stale data. Only a real write will set Passage::issued.
        let abandon=leg.is_some();
        if self.task_exits.contains_key(&key) {
            return Ok(false);
        }
        let a = raw(u);
        let dest = contact::move_to(u);
        if dest != (0, 0) {
            if safe(a, dest, circles) {
                if u.current_mission == 2 && self.stamped(key, v.f, why, 30) {
                    return Ok(true);
                }
            } else {
                io.write(
                    self.rally_order(Order::unit(v.h.array_index, u, move_code(u)).pos(a.0, a.1)),
                    if why=="iron assembly"{"cancel unsafe iron move"}else{"cancel unsafe task move"},
                );
            }
        }
        if gap(a, slot) <= stop {
            return Ok(true);
        }
        let probes = assembly_candidates(v, u, slot, stop, circles,planned,blocked);
        if probes.is_empty() {
            return Ok(false);
        }
        let q = ManeuverQuery {
            probes,
            ..Default::default()
        };
        let reply = io.query(q.clone())?;
        dispatch::validate(&q, &reply)?;
        for r in reply.probes {
            if !r.valid || !r.reachable {
                continue;
            }
            let Some(way) = r.waypoint else { continue };
            let p = (way.x, way.y);
            if blocked.is_some() && !march::direct_to(v,u,vector(p),blocked){continue}
            if recheck && r.distance_cells > gap(a, p) + 0.75 {
                continue;
            }
            let mut ok = safe(a, p, circles);
            if recheck {
                if let Some(s) = io.refreshed(reply.frame)?.filter(|s| s.current_frame > v.f) {
                    if s.economy_session_id != v.snap.s.economy_session_id {
                        return Ok(abandon);
                    }
                    let Some(h) = s
                        .houses
                        .iter()
                        .find(|h| h.self_ == v.h.self_ && !h.defeated)
                    else {
                        return Ok(abandon);
                    };
                    let mut snap = v.snap.combat_snapshot(&s);
                    block_trees(&mut snap);
                    let fresh = View::build(&snap, h);
                    let Some(now) = task_book::lookup(&fresh, key)
                        .filter(|o| o.pointer_house == h.self_ && live(o))
                    else {
                        return Ok(abandon);
                    };
                    if crate::brain::fire::order_locked(fresh.snap,now){return Ok(abandon)}
                    if let Some(pass)=leg.as_ref() {
                        if !pass.aboard(&fresh,now) {return Ok(abandon)}
                        if blocked.is_some() {
                            if !pass.valid(&fresh,now) {return Ok(abandon)}
                            if !march::direct_to(&fresh,now,vector(p),blocked) ||
                                pass.taken(&fresh,now,cell(p)) {continue}
                        }
                    }
                    let risks=match check{
                        raid::Check::Normal=>threats(&fresh,now),
                        raid::Check::Drive=>raid::risks(&fresh,now,None,true),
                        raid::Check::Rider(crew)=>raid::risks(&fresh,now,crew,false),
                    };
                    ok = clear(&fresh, now, p) && safe(raw(now), p, &risks);
                }
            }
            let mut move_order=Order::unit(v.h.array_index, u, move_code(u)).pos(p.0,p.1);
            if why=="approach C4"{move_order.flag=0x5146;}
            if ok && io.write(move_order,why)
            {
                if let Some(pass)=leg.as_mut(){pass.issued=Some(p);}
                self.task_orders.insert(key, (v.f, why.into()));
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn send_iron(&mut self, f: u32, seat: i32, stage: u32, goal: Pos, io: &mut impl Native) {
        if self.iron_sent.is_some_and(|(last, h, n, p)| {
            last <= f && f - last < 75 && (h, n, p) == (seat, stage, goal)
        }) {
            return;
        }
        if io.write(
            Order {
                op: 9,
                seat,
                kind: 0,
                heap: stage,
                x: goal.0,
                y: goal.1,
                ..Default::default()
            },
            "iron stage",
        ) {
            self.iron_sent = Some((f, seat, stage, goal));
        }
    }
    pub(super) fn publish_iron(
        &mut self,
        s: &Snap,
        h: &House,
        book: Option<&Book>,
        io: &mut impl Native,
    ) {
        let mut stage = 0;
        let mut goal = (0, 0);
        if let Some(task) = book.and_then(|b| {
            b.tasks
                .values()
                .find(|t| t.action() == "Iron" && t.stage == Stage::Active)
        }) {
            stage = 1;
            if let Some(p) = task.goal {
                goal = p;
                let keys = task
                    .requests
                    .iter()
                    .filter(|r| !r.terminal())
                    .filter_map(|r| r.unit);
                let mut members = keys
                    .filter_map(|(ptr, uid)| {
                        s.index.get(&ptr).copied().filter(|o| {
                            o.unique_id == uid
                                && o.pointer_house == h.self_
                                && o.object_type != 6
                                && live(o)
                        })
                    })
                    .peekable();
                if !queued(task)
                    && members.peek().is_some()
                    && members.all(|u| {
                        self.free_iron(u)
                            && point(u).0.abs_diff(cell(p).0) <= 1
                            && point(u).1.abs_diff(cell(p).1) <= 1
                    })
                {
                    stage = 2;
                }
            }
        }
        self.send_iron(s.s.current_frame, h.array_index, stage, goal, io);
    }
    fn free_iron(&self, u: &Object) -> bool {
        !self.active.contains(&id(u)) && !self.task_exits.contains_key(&id(u))
    }
    fn hold(&mut self, v: &View, u: &Object, io: &mut impl Native) {
        if !matches!(u.current_mission, 1 | 2)
            && self
                .task_orders
                .get(&id(u))
                .is_some_and(|(_, why)| why == "iron hold")
        {
            return;
        }
        let p = raw(u);
        if io.write(
            Order::unit(v.h.array_index, u, 0x77).pos(p.0, p.1),
            "iron hold",
        ) {
            self.task_orders.insert(id(u), (v.f, "iron hold".into()));
        }
    }
    pub(super) fn iron(
        &mut self,
        v: &View,
        t: &mut Team,
        io: &mut impl Native,
        testing: bool,
    ) -> Result<()> {
        let members = v
            .own
            .iter()
            .copied()
            .filter(|u| u.object_type != 6 && live(u) && belongs(t, u))
            .collect::<Vec<_>>();
        let info = v.snap.intel;
        let production = queued(t);
        if members
            .iter()
            .any(|u| info.shields.get(&u.pointer_self) == Some(&u.unique_id))
        {
            t.stage = Stage::Assault;
        }
        let Some(&lead) = members.first() else {
            t.goal = None;
            self.send_iron(v.f, v.h.array_index, production as u32, (0, 0), io);
            if !production && !t.requests.iter().any(|r| !r.terminal() && r.unit.is_some()) {
                t.close();
            }
            return Ok(());
        };
        let free = members
            .iter()
            .copied()
            .filter(|u| self.free_iron(u)&&!crate::brain::fire::order_locked(v.snap,u))
            .collect::<Vec<_>>();
        let prey = v
            .enemy
            .iter()
            .copied()
            .filter(|e| {
                e.object_type == 1
                    && target_domain(e) == 1
                    && e.parasite_eating_me == 0
                    && !matches!(
                        v.w.name(e),
                        "HARV" | "CMIN" | "SMIN" | "SMON" | "AMCV" | "SMCV" | "PCV"
                    )
                    && !contact::arms(v, lead, e, false).is_empty()
            })
            .map(|u| (u.pointer_self, u))
            .collect::<HashMap<_, _>>();
        let groups = v
            .snap
            .troops
            .list
            .iter()
            .map(|g| {
                g.members
                    .iter()
                    .filter_map(|p| prey.get(p).copied())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        if t.stage == Stage::Assault {
            t.goal = None;
            self.send_iron(v.f, v.h.array_index, 0, (0, 0), io);
            attack(v, &free, &groups, io,"iron attack");
            return Ok(());
        }
        let snapshot;
        let wooded;
        let nav = if v.w.trees.is_empty() {
            v
        } else {
            snapshot = {
                let mut s = v.snap.combat_snapshot(v.snap.s);
                block_trees(&mut s);
                s
            };
            wooded = View::build(&snapshot, v.h);
            &wooded
        };
        let nearest = groups
            .iter()
            .flatten()
            .map(|&e| (march::distance(nav, lead, raw(e), 1., f64::INFINITY), e))
            .filter(|(reach, _)| reach.is_finite())
            .min_by_key(|(reach, _)| reach.to_bits());
        let risks = members
            .iter()
            .map(|u| (u.pointer_self, threats(v, u)))
            .collect::<HashMap<_, _>>();
        let curtain = info
            .supers
            .iter()
            .find(|q| q.seat == v.h.array_index && q.kind == 3);
        let mut goal = None;
        if let Some((_, target)) = nearest {
            let enemies = &risks[&lead.pointer_self];
            let pos = raw(target);
            let nearby = enemies
                .iter()
                .filter(|&&(p, _)| gap(p, pos) <= 12.)
                .map(|&(_, r)| r)
                .fold(0., f64::max);
            let range = curtain.map_or(1.4, |q| q.radius);
            let stand = number_setting(v, "SpiderStandoff", 10.)
                .max(nearby + range + number_setting(v, "AvoidMargin", 3.));
            if let Some(p) = center(&members).filter(|&p| {
                !production
                    && free.len() == members.len()
                    && gap(p, pos) <= stand + number_setting(v, "RetreatDistance", 8.)
                    && (curtain.is_some_and(|q| q.ready) || clearance(p, enemies) >= STENCIL)
            }) {
                t.goal = Some(p);
                self.send_iron(v.f, v.h.array_index, 2, p, io);
                for u in free {
                    self.hold(v, u, io);
                }
                return Ok(());
            }
            goal = rally(nav, &members, pos, enemies, stand, t.rally);
        }
        t.rally = goal;
        t.goal = None;
        self.send_iron(v.f, v.h.array_index, 1, (0, 0), io);
        let moved = evade(nav, &free, &risks, goal, io)?;
        if testing {
            io.observe(serde_json::json!({"iron_rally":goal,"prey":nearest.map(|(_,e)|id(e)),"evaded":moved,"free":free.iter().map(|u|id(u)).collect::<Vec<_>>()}));
        }
        if let Some(goal) = goal {
            let places = slots(&free, goal);
            for u in free {
                if moved.contains(&u.pointer_self) {
                    continue;
                }
                let Some(&p) = places.get(&u.pointer_self) else {
                    continue;
                };
                let danger = &risks[&u.pointer_self];
                if gap(raw(u), p) > 0.35 {
                    self.assemble(nav, u, p, 0.3, danger, io)?;
                } else if clearance(raw(u), danger) > 1. {
                    self.hold(v, u, io);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::{campaign::fixtures::{map,state},tests::replay_setup};
    use serde_json::json;
    #[derive(Default)]
    struct Link{writes:Vec<(Order,String)>,fail:bool,stale:Option<GameState>}
    impl Native for Link{
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
            for p in &mut q.probes{p.valid=true;p.reachable=true;p.waypoint=p.goal;p.distance_cells=0.;}
            q.version=1;Ok(q)
        }
        fn refreshed(&mut self,_f:u32)->Result<Option<GameState>>{Ok(self.stale.clone())}
        fn write(&mut self,q:Order,why:&str)->bool{self.writes.push((q,why.into()));!self.fail}
        fn hold_marker(&self)->bool{true}
    }
    fn setup(w:&mut World,us:&[Pos],targets:&[Pos])->(GameState,Team){
        let mut row=json!({"frame":100,"houses":[[1,1,false,2],[2,2,false,4]],"units":[]});
        let mut t=task_book::example("Iron","DRON",(1,1),(0,0));t.requests.clear();
        for (i,&(x,y)) in us.iter().chain(targets).enumerate(){
            let key=(11+i as u32,1100+i as u32);
            let (h,reg)=if i<us.len(){t.requests.push(task_book::example("Iron","DRON",key,(0,0)).requests.remove(0));(1,"DRON")}else{(2,"LTNK")};
            row["units"].as_array_mut().unwrap().push(json!([key.0,key.1,h,reg,1,x*256+128,y*256+128,100,500,5,0,false,false]));
        }
        (state(w,&row),t)
    }
    fn exercise(w:&World,s:&GameState,t:&mut Team,ready:bool,protected:bool)->Link{
        let mut info=crate::special::Intel::default();
        info.supers.push(crate::special::Super{seat:1,index:4,kind:3,ready,radius:1.4});
        if protected{for u in &s.objects{if u.pointer_house==1{info.shields.insert(u.pointer_self,u.unique_id);}}}
        let mut snap=Snap::new(&info,w,s,&[],[0;4],0,vec![]);
        snap.troops=units::Groups::upper_bound(s);
        let v=View::build(&snap,&s.houses[0]);
        let mut r=Reaction::default();let mut io=Link::default();
        r.iron(&v,t,&mut io,false).unwrap();io
    }
    #[test]
    fn iron_team(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let (s,mut t)=setup(&mut w,&[(21,20)],&[(24,20)]);
        let old=Some(mid((21,20)));t.goal=old;t.rally=old;
        let io=exercise(&w,&s,&mut t,false,false);
        assert!(t.goal.is_none());
        assert_eq!(io.writes[0].0.heap,1);
        let (q,why)=&io.writes[1];
        assert_eq!((q.actor,q.kind,why.as_str()),(11,0x77,"iron evade"));
        assert!(gap((q.x,q.y),mid((24,20)))>3.);
        let (s,mut t)=setup(&mut w,&[(20,20),(22,20)],&[(24,20)]);
        t.rally=Some((40*256,20*256));
        let mut lost=task_book::example("Iron","DRON",(101,200),(0,0)).requests.remove(0);
        lost.state=State::Lost;lost.unit=None;t.requests.push(lost);
        let io=exercise(&w,&s,&mut t,true,false);
        assert_eq!(t.goal,old);let q=io.writes[0].0;
        assert_eq!((q.seat,q.op,q.kind,q.heap,(q.x,q.y)),(1,9,0,2,old.unwrap()));
        let (s,mut t)=setup(&mut w,&[(4,10)],&[(70,20)]);
        t.goal=Some(mid((4,10)));t.rally=t.goal;
        let io=exercise(&w,&s,&mut t,true,false);
        assert!(t.goal.is_none());assert_eq!(io.writes[0].0.heap,1);
        let (mut s,mut t)=setup(&mut w,&[(20,20),(21,20)],&[(20,22),(22,22),(23,22)]);
        s.objects[2].parasite_eating_me=123;
        let io=exercise(&w,&s,&mut t,true,true);
        assert_eq!(t.stage,Stage::Assault);
        let victims=io.writes.iter().filter(|(q,_)|q.kind==0x78).map(|(q,_)|(q.target,q.flag)).collect::<HashSet<_>>();
        assert_eq!(victims,HashSet::from([(14,1103),(15,1104)]));
        let nine=stencil((20,20)).map(|(x,y)|(20+(x-20)/256,20+(y-20)/256)).collect::<Vec<_>>();
        let (mut s,mut t)=setup(&mut w,&nine,&[(40,20)]);
        let tank=w.by("HTNK").unwrap().pointer_self;s.objects[9].pointer_technotypeclass=tank;
        let io=exercise(&w,&s,&mut t,true,false);
        assert_eq!(io.writes[0].0.heap,2);
        assert_eq!(t.goal,Some(mid((20,20))));
    }
    #[test]
    fn iron_safe_prefix(){
        let Some((mut w,_))=replay_setup()else{return};
        map(&mut w,false);
        let (s,_)=setup(&mut w,&[(10,10)],&[]);
        let intel=Default::default();let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);let u=&s.objects[0];
        let goal=mid((24,10));let mut io=Link::default();let mut r=Reaction::default();
        assert!(r.assemble(&v,u,goal,0.,&[(goal,8.)],&mut io).unwrap());
        let leg=io.writes.last().unwrap().0;
        assert!(leg.x>raw(u).0&&gap((leg.x,leg.y),goal)>=8.);
        io.writes.clear();
        assert!(!r.assemble(&v,u,goal,0.,&[(goal,14.)],&mut io).unwrap());
        assert!(io.writes.is_empty());
        let mut newer=s.clone();newer.current_frame+=2;newer.objects[0].unique_id+=1;io.stale=Some(newer);
        assert!(!r.assemble(&v,u,goal,0.,&[(goal,8.)],&mut io).unwrap());
        assert!(io.writes.is_empty());
    }

    #[test]
    fn iron23_path_limits_trees_and_radiation() {
        let Some((mut w,_))=replay_setup() else {return};
        map(&mut w,false);
        let (mut s,_)=setup(&mut w,&[(10,10)],&[]);
        let mut unit=s.objects[0].clone();
        unit.pointer_technotypeclass=w.by("HTNK").unwrap().pointer_self;
        unit.movement_domain=1;
        unit.maneuver_telemetry_version=1;
        unit.immune_radiation=false;
        s.objects[0]=unit;
        let intel=Default::default();
        let path:Vec<_>=(11..=29).map(|x|mid((x,10))).collect();
        let goal=mid((29,10));
        let endpoints=|w:&World,s:&GameState,risk:&[Circle]|{
            let mut snap=Snap::new(&intel,w,s,&[],[0;4],0,vec![]);
            block_trees(&mut snap);
            let v=View::build(&snap,&s.houses[0]);
            assembly_candidates(&v,&s.objects[0],goal,0.,risk,Some(&path),None).iter().map(|p|{
                let q=p.goal.unwrap();
                (q.x,q.y)
            }).collect::<Vec<_>>()
        };
        let threat=[(mid((35,10)),5.)];
        assert_eq!(endpoints(&w,&s,&[]),vec![mid((22,10))]);
        assert_eq!(endpoints(&w,&s,&threat),vec![mid((18,10)),mid((15,10)),mid((11,10))]);
        w.trees.insert((14,10));
        assert_eq!(endpoints(&w,&s,&[]),vec![mid((13,10))]);
        w.trees.insert((11,10));
        assert!(endpoints(&w,&s,&threat).is_empty());
        w.trees.clear();
        let (x,y)=mid((15,10));
        w.rad_frame=s.current_frame;
        w.radiation=vec![ManeuverRadiationSite{x,y,radius:1.,level:100,frames_left:24,..Default::default()}];
        assert_eq!(endpoints(&w,&s,&[]),vec![mid((13,10))]);
        s.objects[0].immune_radiation=true;
        assert_eq!(endpoints(&w,&s,&[]),vec![mid((22,10))]);
        s.objects[0].immune_radiation=false;
        w.radiation[0].frames_left=0;
        assert_eq!(endpoints(&w,&s,&[]),vec![mid((22,10))]);
    }

    #[test]
    fn iron23_evade_refresh_risk_and_ownership() {
        let Some((mut w,_))=replay_setup() else {return};
        map(&mut w,false);
        let (mut s,_)=setup(&mut w,&[(20,20)],&[(23,20)]);
        let intel=Default::default();
        let circles=vec![(mid((23,20)),6.)];
        let risk=HashMap::from([(11,circles.clone())]);
        let mut io=Link::default();
        let p=mid((13,20));
        {
            let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);let u=&s.objects[0];
            let q=evade_options(&v,u,&circles,Some(p));
            assert_eq!(q.len(),6);
            assert!(q.iter().all(|x|x.max_cells==16.));
            let mut r=probe(u,p,16.);
            r.waypoint=r.goal;r.distance_cells=7.851;
            assert!(!validate_escape(&v,u,&r,&circles,&mut io));
            r.distance_cells=7.85;
            assert!(!validate_escape(&v,u,&r,&[(mid((18,20)),6.)],&mut io));
            assert!(io.writes.is_empty());
            assert!(validate_escape(&v,u,&r,&circles,&mut io));
            assert_eq!(io.writes.len(),1);
            for mode in 0..5 {
                let mut next=s.clone();next.current_frame+=1;
                match mode {
                    0=>next.objects[0].unique_id+=10,
                    1=>next.objects[0].pointer_house=2,
                    2=>next.houses[0].defeated=true,
                    3=>next.objects.truncate(1),
                    _=>next.objects[1].coordinates.as_mut().unwrap().x=17*256+128,
                }
                io.stale=Some(next);io.writes.clear();
                assert!(evade(&v,&[u],&risk,Some(p),&mut io).unwrap().is_empty(),"mode {mode}");
                assert!(io.writes.is_empty());
            }
        }
        s.objects[0].current_mission=2;
        s.objects[0].destination=Some(xy(p));
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);let u=&s.objects[0];
        let mut r=probe(u,p,16.);r.waypoint=r.goal;r.distance_cells=7.;
        assert!(validate_escape(&v,u,&r,&circles,&mut io));
        assert!(io.writes.is_empty());
    }

    #[derive(Default)]
    struct Journal {positions:HashMap<Ptr,Pos>,mode:usize,accept:bool,events:Vec<serde_json::Value>}
    impl Native for Journal {
        fn query(&mut self,mut q:ManeuverQuery)->Result<ManeuverQuery>{
            self.events.push(json!(["Q",q.probes.iter().map(|p| {
                let g=p.goal.unwrap(); json!([p.unit,p.unique_id,g.x,g.y,p.max_cells])
            }).collect::<Vec<_>>()]));
            for (j,p) in q.probes.iter_mut().enumerate(){
                p.valid=true;p.reachable=self.mode!=1||j!=0;p.waypoint=p.goal;
                let g=p.goal.unwrap();p.distance_cells=gap(self.positions[&p.unit],(g.x,g.y))+if self.mode==2&&j==0{2.}else{0.};
            }
            q.version=1;Ok(q)
        }
        fn write(&mut self,q:Order,_:&str)->bool{
            if q.op==9{
                self.events.push(json!(["S",q.seat,q.heap,[q.x,q.y]]));return self.accept
            }
            self.events.push(json!(["W",q.actor,q.kind,[q.x,q.y],q.target,q.flag]));true
        }
        fn hold_marker(&self)->bool{true}
    }
    #[test]
    fn iron23_continuous(){
        let Some((mut w,dir))=replay_setup()else{return};
        map(&mut w,false);
        let input:serde_json::Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("iron23-input.json")).unwrap()).unwrap();
        let(mut frames,mut errors,mut calls)=(0,0,0);
        for (i,episode)in input[1].as_array().unwrap().iter().enumerate(){
            let mut r=Reaction::default();
            let mut book=Book::default();
            for (j,row) in episode.as_array().unwrap().iter().enumerate(){
                let mut s=state(&mut w,row);let n=row["n"].as_u64().unwrap() as usize;
                w.trees=serde_json::from_value(row["trees"].clone()).unwrap();
                if row["infected"]==true{s.objects[n].parasite_eating_me=1;}
                let mut intel=crate::special::Intel::default();
                intel.supers.push(crate::special::Super{seat:1,index:4,kind:3,ready:row["ready"]==1,radius:1.4});
                if row["shield"]==1{for u in &s.objects[..n]{intel.shields.insert(u.pointer_self,u.unique_id);}}
                let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
                snap.troops=units::Groups::upper_bound(&s);
                let v=View::build(&snap,&s.houses[0]);
                if j==0{
                    let mut t=task_book::example("Iron","DRON",id(&s.objects[0]),(0,0));
                    for u in &s.objects[1..n]{t.requests.push(task_book::example("Iron","DRON",id(u),(0,0)).requests.remove(0));}
                    if row["pending"]==true{
                        let mut pending=task_book::example("Iron","DRON",(0,0),(0,0)).requests.remove(0);
                        pending.state=State::Waiting;pending.unit=None;t.requests.push(pending);
                    }
                    book.tasks.insert(t.name.clone(),t);
                }
                if j==3&&book.tasks[0].requests.len()>n{book.tasks[0].requests[n].state=State::Lost;}
                r.active.clear();
                if row["occupied"]==true{r.active.insert(id(&s.objects[0]));}
                let mut io=Journal{positions:s.objects.iter().map(|u|(u.pointer_self,raw(u))).collect(),mode:i%3,accept:row["ok"]==true,..Default::default()};
                r.publish_iron(&snap,v.h,Some(&book),&mut io);
                r.iron(&v,&mut book.tasks[0],&mut io,false).unwrap();
                r.publish_iron(&snap,v.h,Some(&book),&mut io);
                r.publish_iron(&snap,v.h,Some(&book),&mut io);
                let t=&book.tasks[0];
                let got=json!([format!("{:?}",t.stage).to_lowercase(),t.goal,t.rally]);
                let want=json!([row["stage"],row["goal"],row["rally"]]);
                let expect=row["calls"].as_array().unwrap();
                if got!=want||io.events!=*expect{
                    if errors<8{
                        let k=io.events.iter().zip(expect).take_while(|(a,b)|a==b).count();
                        eprintln!("{i} f{} {got} vs {want} event {k}: {} vs {}",v.f,json!(io.events.get(k)),json!(expect.get(k)));
                    }
                    errors+=1;
                }
                frames+=1;calls+=expect.len();
            }
        }
        eprintln!("iron continuous {frames} frames {calls} calls {errors} differences");
        assert_eq!((frames,errors),(768,0));
    }
}
