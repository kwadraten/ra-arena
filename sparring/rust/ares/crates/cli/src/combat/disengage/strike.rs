//! A short, revocable lease on a single submitted volley. Never persist
//! observation aliases. Missing, ambiguous, or interrupted contact means
//! leave the line, not that the opponent has lost an asset.
use super::*;

#[derive(Default)]
pub(in crate::combat) struct Memory(Vec<Active>);

#[derive(Clone)]
struct Participant {
    id: Actor,
    code: String,
    hp: i32,
    last: Cell,
}

#[derive(Clone)]
struct Active {
    frame: u32,
    since: u32,
    until: u32,
    owner: String,
    code: String,
    pos: Cell,
    initial: Cell,
    start_hp: Option<i32>,
    peeled: Option<Actor>,
    members: Vec<Participant>,
    shooters: Vec<Actor>,
}
pub(in crate::combat) struct Pending {
    state: Active,
    /// None only for a previous, already submitted order kept intact.
    orders: Vec<(Actor, Option<String>)>,
}

pub(super) fn window(at: i32) -> i32 {
    (((at + STEP - 1) / STEP + 2) * STEP).clamp(3 * STEP, HORIZON)
}
pub(super) fn trackable(t: &Turn, e: Target) -> bool {
    let owner = text(e.object.raw, "owner");
    !owner.is_empty()
        && !t.intel.targets.iter().any(|q| {
            q.enemy
                && q.object.id != e.object.id
                && q.object.code == e.object.code
                && text(q.object.raw, "owner") == owner
                && point(e.center()).distance(point(q.center())) <= SCALE + q.stats.speed * STEP
        })
}

impl Pending {
    pub(super) fn deadline(&self) -> u32 {
        self.state.until
    }
    pub(super) fn new(
        t: &Turn,
        g: &Group,
        e: Target,
        at: i32,
        orders: Vec<(Actor, Option<String>)>,
    ) -> Self {
        let wait = window(at);
        Self {
            state: Active {
                frame: t.w.frame,
                since: t.w.frame,
                until: t.w.frame.saturating_add(wait as u32),
                owner: text(e.object.raw, "owner").to_owned(),
                code: e.object.code.to_owned(),
                pos: e.center(),
                initial: e.center(),
                start_hp: e.object.hp,
                peeled: None,
                members: g
                    .members
                    .iter()
                    .map(|m| Participant {
                        id: m.id,
                        code: m.u.code.to_owned(),
                        hp: m.hp,
                        last: m.u.pos,
                    })
                    .collect(),
                shooters: orders.iter().map(|(id, _)| *id).collect(),
            },
            orders,
        }
    }
    fn submitted(&self, t: &Turn, orders: &[String]) -> bool {
        !self.orders.is_empty()
            && self.orders.iter().all(|(id, key)| {
                if let Some(k) = key {
                    return orders.contains(k);
                }
                t.ids.get(*id).is_some_and(|u| {
                    !t.w.actions(u).any(|v| orders.iter().any(|o| v["id"] == *o))
                        && !orders
                            .iter()
                            .any(|o| o.starts_with("r:") && o.split(':').nth(3) == Some(u.id))
                })
            })
    }
}

impl Active {
    fn target<'a>(&self, t: &Turn<'_, 'a>) -> Result<Target<'a>, &'static str> {
        // One cell of rounding error plus the possible movement this tick.
        let mut candidates = t.intel.targets.iter().copied().filter(|e| {
            e.enemy
                && e.object.code == self.code
                && text(e.object.raw, "owner") == self.owner
                && point(e.center()).distance(point(self.pos)) <= SCALE + e.stats.speed * STEP
        });
        let contact = candidates.next().ok_or("lost")?;
        if candidates.next().is_some() {
            return Err("ambiguous");
        }
        Ok(contact)
    }
    /// Withdraw one exposed shooter after the opening volley has had
    /// time to land. Current HP loss is evidence of contact, not evidence
    /// that a particular shell is in flight or that it will hit.
    fn exposed<'a>(&self, t: &Turn, g: &Group<'a>, e: Target) -> Option<Member<'a>> {
        if !t.policy.knobs.on("peel")
            || self.peeled.is_some()
            || self.shooters.len() < 2
            || t.w.frame.saturating_sub(self.since) < 2 * STEP as u32
            || e.object.hp? >= self.start_hp?
        {
            return None;
        }
        let (_, remaining) = crate::calibration::bucket(e.stats.full, e.object.hp?)?;
        let first = crate::calibration::bucket(e.stats.full, self.start_hp?)?.0;
        let near = g
            .members
            .iter()
            .copied()
            .filter(|m| {
                let h = m.s.hit(&e.stats);
                let d = point(m.u.pos).distance(point(e.center()));
                self.shooters.contains(&m.id) && d >= h.min && d <= h.range && h.damage > 0
            })
            .collect::<Vec<_>>();
        near.iter()
            .copied()
            .filter_map(|m| {
                let pct = m.u.hp?;
                let drop = t.ids.previous.get(&m.id)?.1? - pct;
                if drop < 20 || pct > 65 || first - remaining < m.s.hit(&e.stats).damage / 2 {
                    return None;
                }
                // A reserve shot can finish the upper edge of the HP bucket
                // without stepping forward. Never extend the original deadline.
                let reach = near.iter().any(|p| {
                    p.id != m.id
                        && p.s.hit(&e.stats).damage >= remaining
                        && p.u.pos.d(e.center()) >= m.u.pos.d(e.center())
                });
                reach.then_some(((Reverse(drop), pct, m.u.pos.d(e.center()), m.id), m))
            })
            .min_by_key(|v| v.0)
            .map(|v| v.1)
    }

    /// A new tracking number cannot inherit a prior order. At most one
    /// nearby vehicle of the same type can fill each vacancy for the exit
    /// alone. Keep any other committed formation intact.
    fn recover<'a>(
        &self,
        t: &Turn,
        a: &Activity,
        roster: &[Member<'a>],
        members: &mut Vec<Member<'a>>,
    ) -> usize {
        let mut holes = self
            .members
            .iter()
            .filter(|x| t.ids.get(x.id).is_none())
            .collect::<Vec<_>>();
        if holes.is_empty() {
            return 0;
        }
        let before = members.len();
        for &m in roster {
            if holes.is_empty() {
                break;
            }
            if a.occupied.contains(&m.id) || t.ids.previous.contains_key(&m.id) {
                continue;
            }
            if !members.is_empty()
                && !members.iter().any(|b| {
                    a.assignments[&b.id].group == a.assignments[&m.id].group
                        && b.u.pos.d(m.u.pos) <= 16
                })
            {
                continue;
            }
            let nearest = holes
                .iter()
                .enumerate()
                .filter(|(_, b)| b.code == m.u.code && b.last.d(m.u.pos) <= 9)
                .min_by_key(|(_, b)| (b.last.d(m.u.pos), b.id));
            if let Some((j, _)) = nearest {
                holes.swap_remove(j);
                members.push(m);
            }
        }
        members.len() - before
    }

    fn review<'a>(
        &self,
        t: &Turn<'_, 'a>,
        a: &Activity,
        g: &Group<'a>,
        e: Target<'a>,
    ) -> Result<(), &'static str> {
        if t.w.frame >= self.until {
            return Err("deadline");
        }
        if self.initial.d(e.center()) > 4 {
            return Err("escaped");
        }
        if g.members.len() < self.members.len() {
            return Err("incomplete");
        }
        for m in &g.members {
            let Some(p) = self.members.iter().find(|p| p.id == m.id) else {
                return Err("incomplete");
            };
            // A front member is in danger of dying to the immediately
            // available response. Do not wait for an assumed future impact.
            if m.hp < p.hp
                && g.enemies.iter().any(|q| {
                    let h = q.target.stats.hit(&m.s);
                    h.damage >= m.hp
                        && point(q.target.center()).distance(point(m.u.pos)) <= h.range + SCALE
                })
            {
                return Err("risk");
            }
            if !self.shooters.contains(&m.id) {
                continue;
            }
            let Some(offer) =
                t.w.actions(m.u)
                    .find(|v| v["kind"] == "attack" && v["target"] == e.object.id)
            else {
                return Err("unavailable");
            };
            let h = m.s.hit(&e.stats);
            let d = point(m.u.pos).distance(point(e.center()));
            if h.damage <= 0
                || d < h.min
                || !forecast::permitted(t, a, *m, e, Intent::Offered(offer), d, h)
            {
                return Err("boundary");
            }
        }
        Ok(())
    }
}

impl Memory {
    pub(in crate::combat) fn register(
        &mut self,
        t: &Turn,
        orders: &[String],
        pending: &mut Vec<Pending>,
        records: &mut [Record],
    ) {
        self.0.clear();
        if t.policy.knobs.on("memory")
            && t.policy.knobs.on("strike-exit")
            && t.policy.knobs.on("disengage")
        {
            for p in pending.drain(..) {
                let retained = self.0.len() < GROUPS && p.submitted(t, orders);
                if t.policy.record_economy
                    && let Some(actor) = p.state.shooters.first()
                    && let Some(r) = records.iter_mut().find(|r| {
                        r.data["originFrame"] == p.state.since
                            && r.data["members"]
                                .as_array()
                                .is_some_and(|ids| ids.iter().any(|x| *x == actor.0))
                    })
                {
                    r.data["retained"] = json!(retained);
                }
                if retained {
                    self.0.push(p.state)
                }
            }
        }
    }
    pub(super) fn resume<'a>(
        &self,
        combat: &Combat,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        r: &mut Report,
        out: &mut Plan<'a>,
        occupied: &mut BTreeSet<Cell>,
    ) {
        if self.0.is_empty()
            || t.ids.elapsed != STEP as u32
            || !t.policy.knobs.on("memory")
            || !t.policy.knobs.on("strike-exit")
        {
            return;
        }
        let roster = available(combat, t, a)
            .into_values()
            .flatten()
            .collect::<Vec<_>>();
        for old in self
            .0
            .iter()
            .filter(|p| p.frame.checked_add(STEP as u32) == Some(t.w.frame))
        {
            let mut members = Vec::new();
            let mut deferred = Vec::new();
            for p in &old.members {
                let Some(order) = a.assignments.get(&p.id) else {
                    continue;
                };
                if !t.ids.previous.contains_key(&p.id)
                    || order.role == Role::Scout
                    || a.breaking_goals.contains_key(&p.id)
                    || a.psychic.contains_key(&p.id)
                    || a.riders.contains_key(&p.id)
                    || t.intel.directive.trade.active()
                        && t.intel.directive.trade.force.contains(&p.id)
                {
                    continue;
                }
                if let Some(m) = member(combat, t, p.id)
                    && m.u.code == p.code
                    && p.last.d(m.u.pos) <= 144
                {
                    // A current emergency or campaign withdrawal owns the
                    // command channel. Still retain the actor in the exit.
                    if order.role == Role::Withdraw || a.occupied.contains(&p.id) {
                        deferred.push(p.id.0);
                    } else if order.group.is_none_or(|g| g == 0) {
                        continue;
                    }
                    members.push(m);
                }
            }
            let recovered = old.recover(t, a, &roster, &mut members);
            let Some(first) = members.first() else {
                continue;
            };
            let column = a.assignments[&first.id].group.unwrap_or(0);
            let Some(g) = group(t, column, members) else {
                continue;
            };
            if protect(t, a, &g) {
                a.site_defense.extend(&g.responders);
                continue;
            }
            let current = old.target(t);
            let target = current.map_or(old.pos, |e| e.center());
            let review = current.and_then(|e| {
                if !deferred.is_empty() {
                    return Err("interrupted");
                }
                if recovered > 0 {
                    return Err("incomplete");
                }
                old.review(t, a, &g, e).map(|()| e)
            });
            // On exit rescue adjacent members of this *current* local
            // formation, including actors temporarily detached during
            // the strike. Never grant them the earlier attack order.
            let mut joined = recovered;
            let g = if review.is_err() && g.members.len() < MEMBERS {
                let ids = columns(a, &g);
                let mut released = g.members.clone();
                released.extend(
                    roster
                        .iter()
                        .copied()
                        .filter(|m| {
                            let order = a.assignments[&m.id];
                            let local = matches!(order.role, Role::Cover | Role::Intercept)
                                && order.goal.d(target) <= 64
                                && m.u.pos.d(target) <= 100;
                            local
                                && t.ids.previous.contains_key(&m.id)
                                && !a.occupied.contains(&m.id)
                                && order.group.is_some_and(|id| ids.contains(&id))
                                && !self
                                    .0
                                    .iter()
                                    .any(|p| p.members.iter().any(|q| q.id == m.id))
                                && g.members.iter().any(|p| p.u.pos.d(m.u.pos) <= 16)
                        })
                        .take(MEMBERS - g.members.len()),
                );
                if released.len() > g.members.len()
                    && let Some(full) = group(t, column, released)
                    && !protect(t, a, &full)
                {
                    joined += full.members.len() - g.members.len();
                    full
                } else {
                    g
                }
            } else {
                g
            };
            let goal = lanes::goal(t, &g, target);
            let mut pending = Vec::new();
            let mut peeling = None;
            let (mode, cause, held) = match review {
                Ok(e) => {
                    let mut next = old.clone();
                    for p in &mut next.members {
                        if let Some(u) = t.ids.get(p.id) {
                            p.last = u.pos;
                        }
                    }
                    next.frame = t.w.frame;
                    next.pos = e.center();
                    let mut orders = Vec::new();
                    if let Some(m) = old.exposed(t, &g, e)
                        && let Some(cmd @ (Intent::Route(..) | Intent::Offered(_))) =
                            lanes::escape(t, a, &g, m, goal, target, occupied)
                        && let Some(key) = dispatch(t, r, out, m.id, cmd, 180)
                    {
                        next.peeled = Some(m.id);
                        next.shooters.retain(|id| *id != m.id);
                        pending.push(key.clone());
                        orders.push((m.id, Some(key)));
                        peeling = Some(m.id.0);
                    }
                    orders.extend(next.shooters.iter().map(|&id| (id, None)));
                    let held = next.shooters.len();
                    reserve(a, &g, e, &next.shooters);
                    r.strikes.push(Pending {
                        state: next,
                        orders,
                    });
                    if peeling.is_some() {
                        a.events.push("standoff_peel");
                        ("peel", "exposed", held)
                    } else {
                        a.events.push("standoff_watch");
                        ("watch", "visible", held)
                    }
                }
                Err(reason) => {
                    pending = leave(t, a, r, out, &g, (goal, target), occupied);
                    a.events.push("standoff_release");
                    ("disengage", reason, 0)
                }
            };
            if t.policy.record_economy {
                let data = json!({"group":g.id,"members":g.members.iter().map(|m|m.id.0).collect::<Vec<_>>(),
                    "mode":mode,"target":[old.code,target.0,target.1],"targetVisible":current.is_ok(),
                    "originMembers":old.members.iter().map(|p|p.id.0).collect::<Vec<_>>(),
                    "joined":joined,"recovered":recovered,"deferred":deferred,"peeling":peeling,"cause":cause,"originFrame":old.since,"deadline":old.until,"goal":[goal.0,goal.1],
                    "columns":columns(a,&g),"ordered":pending.len(),"held":held,"accepted":0});
                r.forecast.disengage.push(Record {
                    data,
                    pending,
                    cover: Vec::new(),
                });
            }
        }
    }
}
