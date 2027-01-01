//! Conditional effects at contact. Ownership, delivery and command legality
//! must be checked separately by the caller. No credit for speculative sales.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    pub status: Status,
    /// Uninterrupted active updates, 0 means unknown or no fixed duration.
    pub updates: i32,
    pub range: i32,
    pub min: i32,
}

impl Stats {
    pub fn channel(&self, d: &Stats) -> Option<super::Channel> {
        let s = self.selected(d)?;
        if s.range <= 0
            || s.verses.get(d.armor).copied().unwrap_or(0) == 0
            || d.immune & s.flags != 0
        {
            return None;
        }
        let updates = match s.status {
            Status::None => return None,
            Status::Frenzy => {
                if d.immune_to_control() || d.building {
                    return None;
                }
                s.damage(d)
            }
            Status::Erase => {
                if !d.body_known || s.base <= 0 {
                    return None;
                }
                (d.full.saturating_mul(10) - 1) / s.base + 1
            }
            Status::Lift if d.mode.infantry || d.air || d.building || s.base <= d.size => {
                return None;
            }
            Status::Strike if !d.mode.strikeable => return None,
            Status::Drain if !d.mode.drainable => return None,
            Status::Charge => self.mode.delay,
            _ => 0,
        };
        Some(Channel {
            status: s.status,
            updates,
            range: s.range,
            min: s.min,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Service {
    /// Remaining replacement value on one side, not cash.
    pub captured: i32,
    pub repaired: i32,
    pub stolen: Option<i32>,
    pub blackout: u32,
    pub cost: i32,
}
impl Service {
    /// Transfer both sides only for a confirmed enemy, never a neutral site.
    pub fn net_enemy(&self) -> i32 {
        self.captured
            .saturating_add(self.stolen.unwrap_or(0))
            .saturating_mul(2)
            .saturating_sub(self.cost)
    }
    pub fn net_repair(&self) -> i32 {
        self.repaired - self.cost
    }
}

impl Book {
    /// Alternative ownership branches, never sum net_repair and net_enemy.
    /// Startup grants, production denial, repairs over time and oil ticks are excluded.
    pub fn service(
        &self,
        agent: &Stats,
        site: &Stats,
        hp_percent: i32,
        enemy_cash: Option<i32>,
    ) -> Option<super::Service> {
        if !site.building || !agent.cost_known || !(1..=100).contains(&hp_percent) {
            return None;
        }
        let mut value = Service {
            cost: agent.price,
            ..Default::default()
        };
        if agent.engineer {
            if !site.cost_known {
                return None;
            }
            if site.capturable {
                value.captured = site.price * hp_percent / 100
            }
            if site.mode.repairable {
                value.repaired = site.price * (100 - hp_percent) / 100
            }
            if !site.capturable && value.repaired == 0 {
                return None;
            }
        } else if agent.spy && site.spyable && !site.mode.radar {
            if site.power > 0 {
                value.blackout = self.spy_blackout
            } else if !site.mode.spy_special && site.storage > 0 {
                value.stolen = enemy_cash
                    .filter(|&x| x >= 0)
                    .map(|x| (i64::from(x) * i64::from(self.spy_percent) / 100) as i32);
            } else {
                return None;
            }
        } else {
            return None;
        }
        Some(value)
    }

    /// Bales in a single conventional trip. No refinery multiplier or AI bonus.
    pub fn load_value(&self, miner: &Stats, ore: i32, gems: i32) -> Option<i32> {
        if !miner.mode.harvester
            || miner.storage <= 0
            || ore < 0
            || gems < 0
            || ore.checked_add(gems)? > miner.storage
        {
            return None;
        }
        Some(ore * self.ore + gems * self.gems)
    }

    /// Savings on one eligible order before this plant, not on an already discounted quote.
    pub fn industry(&self, plant: &Stats, undiscounted: i32) -> Option<i32> {
        if !plant.building
            || !(0..1000).contains(&plant.units_cost)
            || !(0..=1_000_000).contains(&undiscounted)
        {
            return None;
        }
        Some(undiscounted - undiscounted * plant.units_cost / 1000)
    }
}
