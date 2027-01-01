//! Rank quiet guard posts against a second intruder that can choose any
//! entrance. This is coverage planning, never authority to attack a contact.
use super::*;

#[derive(Clone, Copy)]
struct Entry {
    pos: Cell,
    door: Cell,
    risk: i32,
}

#[derive(Default)]
pub(super) struct Network {
    sites: Vec<Entry>,
    // Static reveal and a dog's local guard scan have different edges.
    patrols: Vec<(Cell, i32)>,
    sensors: Vec<(Cell, i32)>,
}

fn radius(t: &Turn, dog: Object) -> i32 {
    let s = t.book.profile(dog);
    if s.detector && dog.hp != Some(0) {
        (s.secondary.range / SCALE).clamp(0, 8)
    } else {
        0
    }
}

impl Network {
    pub(super) fn read(t: &Turn, guards: &BTreeMap<Actor, Post>, alarm: bool) -> Self {
        let mut plan = Self::default();
        if alarm
            || t.intel.knowledge.provenance.alert.is_some()
            || !sentries::late(t)
            || !t.policy.knobs.on("guard-network")
            || t.w.bases.len() > 64
            || t.w.units.len() > 256
        {
            return plan;
        }
        let goal = t.map.atlas.opposite.unwrap_or(t.w.rally);
        for &b in &t.w.bases {
            let s = t.book.profile(b);
            if !s.spyable || b.hp == Some(0) {
                continue;
            }
            let risk = if s.power > 0 && t.book.spy_blackout > 0 {
                2700 + t.book.spy_blackout.min(1600) as i32
            } else if s.storage > 0 && t.book.spy_percent > 0 {
                1100 + t.w.cash.unwrap_or(0).clamp(0, 14000) * t.book.spy_percent.min(100) / 100
            } else if t.book.kind(b.code) == Kind::Factory {
                4000
            } else if t.book.kind(b.code) == Kind::Lab {
                3600
            } else if t.book.kind(b.code) == Kind::Barracks {
                2300
            } else {
                continue;
            };
            let (w, h) = s.footprint;
            let door = Cell(
                goal.0.clamp(b.pos.0, b.pos.0 + w.clamp(1, 6) - 1),
                goal.1.clamp(b.pos.1, b.pos.1 + h.clamp(1, 6) - 1),
            );
            plan.sites.push(Entry {
                pos: b.pos,
                door,
                risk,
            });
        }
        if plan.sites.len() < 2 {
            return Self::default();
        }
        for &b in &t.w.bases {
            let s = t.book.profile(b);
            if s.detector
                && b.hp != Some(0)
                && s.detect_range > 0
                && (!s.powered || t.w.surplus.is_some_and(|v| v >= 0))
            {
                plan.sensors.push((b.pos, s.detect_range.clamp(1, 32)));
            }
        }
        for (&id, post) in guards {
            if let Some(u) = t.ids.get(id) {
                plan.book(t, u, if post.on_station { u.pos } else { post.goal });
            }
        }
        plan
    }

    pub(super) fn book(&mut self, t: &Turn, dog: Object, goal: Cell) {
        if !self.sites.is_empty() {
            let reach = radius(t, dog);
            if reach >= 3 {
                self.patrols.push((goal, reach));
            }
        }
    }

    // Compare exposed points after assignment. A scanner may help at two
    // entrances. Prefer protecting the worst remaining gap, then the sum.
    fn cost(&self, p: Cell, reach: i32) -> i64 {
        let mut worst = 0;
        let mut total = 0;
        for site in &self.sites {
            let loss = self
                .patrols
                .iter()
                .copied()
                .chain([(p, reach)])
                .map(|(goal, r)| (goal, r, false))
                .chain(self.sensors.iter().map(|&(goal, r)| (goal, r, true)))
                .map(|(goal, r, fixed)| {
                    let d = goal.d(site.door).max(goal.d(site.pos));
                    let radius = r * r;
                    if d > radius || fixed && d == radius {
                        site.risk
                    } else {
                        site.risk * d / (2 * radius)
                    }
                })
                .min()
                .unwrap_or(site.risk);
            worst = worst.max(loss);
            total += i64::from(loss);
        }
        total + 2 * i64::from(worst)
    }

    pub(super) fn select<'a>(
        &self,
        t: &Turn,
        dog: Object<'a>,
        assets: Vec<Object<'a>>,
        covered: &BTreeSet<Cell>,
        alarm: bool,
    ) -> Option<(Object<'a>, Cell, bool)> {
        let mut offers = assets
            .into_iter()
            .filter_map(|b| Some((b, vantage(t, b, dog, covered, alarm)?)));
        let (first, at) = offers.next()?;
        let reach = radius(t, dog);
        if self.sites.is_empty() || reach < 3 || alarm {
            return Some((first, at, false));
        }
        let base = self.cost(at, reach);
        let mut best = (first, at, false);
        let mut score = base;
        for (asset, goal) in offers.take(6) {
            let extra = (dog.pos.d(goal).isqrt() - dog.pos.d(at).isqrt()).max(0);
            let cost = self.cost(goal, reach) + i64::from(extra * 40);
            // Keep the existing priority for close calls and exact ties.
            if cost + 400 < base && cost < score {
                best = (asset, goal, true);
                score = cost;
            }
        }
        Some(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_static_reveal_circle_excludes_its_boundary() {
        let mut n = Network::default();
        n.sites.push(Entry {
            pos: Cell(14, 10),
            door: Cell(15, 10),
            risk: 4000,
        });
        let out = Cell(44, 20);
        let exposed = n.cost(out, 4);
        n.sensors.push((Cell(10, 10), 5));
        assert_eq!(n.cost(out, 4), exposed);
        n.sensors[0].0 = Cell(11, 10);
        assert!(n.cost(out, 4) < exposed);
    }

    #[test]
    fn reservations_affect_only_gaps_inside_the_reach_of_a_real_post() {
        let mut q = Network::default();
        for (x, y, risk) in [(10, 10, 4000), (12, 10, 2300), (20, 10, 3600)] {
            q.sites.push(Entry {
                pos: Cell(x, y),
                door: Cell(x + 1, y),
                risk,
            });
        }
        let a = Cell(11, 11); // covers both of the close entries
        let b = Cell(20, 11);
        assert!(q.cost(a, 5) < q.cost(b, 5));
        q.patrols.push((a, 5));
        assert!(q.cost(b, 5) < q.cost(a, 5));
        q.patrols[0] = (Cell(6, 10), 3);
        assert!(q.cost(a, 5) < q.cost(b, 5));
        q.patrols.clear();
        assert!(q.cost(a, 5) < q.cost(b, 5));
    }
}
