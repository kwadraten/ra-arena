//! Account for visible local production setbacks separately from friendly
//! attrition. We cannot distinguish a kill from a sale or a capture. Prices
//! are a replacement-cost proxy, never a claim about the enemy's wallet.
use super::*;

#[derive(Debug, Default, Clone, Copy)]
pub(in crate::operations) struct Gains {
    pub sites: usize,
    pub major: usize,
    pub replacement: i32,
}
#[derive(Default)]
pub(super) struct Facilities(Vec<Observation>);
struct Observation {
    pos: Cell,
    code: String,
    cost: i32,
    best: i32,
    hp: i32,
    seen: u32,
    absent: Option<u32>,
}

fn producer(book: &crate::rules::Book, name: &str) -> bool {
    use crate::rules::Kind;
    matches!(
        book.kind(name),
        Kind::ConYard | Kind::Factory | Kind::Refinery | Kind::Barracks
    )
}

impl Facilities {
    pub(super) fn update(&mut self, t: &Turn, center: Cell, owner: &str) -> Gains {
        let now = t.w.frame;
        let mut loss = Gains::default();
        if owner.is_empty() || !t.policy.knobs.on("campaign-gains") {
            return loss;
        }
        // Check the whole current seat for production buildings first.
        // A crowd of mobile units cannot push a still-present factory
        // past the observation cap and manufacture a disappearance.
        let theirs = |u: &Object| text(u.raw, "owner") == owner && t.w.enemy(u.id);
        let known = t
            .w
            .targets
            .values()
            .copied()
            .filter(|u| {
                center.d(u.pos) <= 24 * 24 && producer(t.book, u.code) && building(*u) && theirs(u)
            })
            .take(25)
            .collect::<Vec<_>>();
        if known.len() > 24 {
            self.0.clear();
            return loss;
        }
        let mobile_yard = t.w.targets.values().any(|u| {
            center.d(u.pos) <= 36 * 36
                && !building(*u)
                && t.book.yard_for(u.code).is_some()
                && theirs(u)
        });
        for &o in &known {
            let Some(hp) = o.hp else {
                continue;
            };
            if let Some(record) = self
                .0
                .iter_mut()
                .find(|e| e.pos == o.pos && e.code == o.code)
            {
                // An unexplained gap or a replacement at the same position
                // needs a fresh observed fall in health.
                record.best = if now.saturating_sub(record.seen) > 16 || record.absent.is_some() {
                    hp
                } else {
                    record.best.max(hp)
                };
                record.hp = hp;
                record.seen = now;
                record.absent = None;
            } else if self.0.len() < 24 {
                let s = t.book.profile(o);
                if s.cost_known && s.price > 0 {
                    self.0.push(Observation {
                        pos: o.pos,
                        code: o.code.to_owned(),
                        cost: s.price.min(10000),
                        best: hp,
                        hp,
                        seen: now,
                        absent: None,
                    });
                }
            }
        }
        for e in &mut self.0 {
            let name = e.code.as_str();
            let yard = t.book.kind(name) == crate::rules::Kind::ConYard;
            if e.seen == now
                || e.hp > 30
                || e.best - e.hp < 20
                || now.saturating_sub(e.seen) > 768
                || !t.map.visible(e.pos)
                || yard && mobile_yard
                || known.iter().any(|o| o.code == name)
            {
                e.absent = None;
                continue;
            }
            let previous = e.absent.unwrap_or(e.seen);
            if previous.saturating_add(16) != now {
                e.absent = None;
                continue;
            }
            if e.absent.is_some() {
                loss.sites += 1;
                loss.major += usize::from(yard || t.book.kind(name) == crate::rules::Kind::Factory);
                loss.replacement += e.cost;
            }
            e.absent = Some(now);
        }
        loss
    }
}
