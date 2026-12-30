//! A launcher slot is a trigger, never a proxy for its payload. Retain the
//! separate child, normal/elite blast table and minimum replenishment model.
use super::*;

#[derive(Clone, Debug)]
pub struct Spawn {
    pub kind: String,
    pub speed: i32,
    pub simultaneous: i32,
    pub prep: i32,
    pub refill: i32,
    warheads: [Option<Slot>; 2],
}

impl Spawn {
    pub(super) fn parse(ini: &Ini, owner: &Section) -> Option<Self> {
        let general = ini.get("General")?;
        let name = owner.get("Spawns")?;
        let child = ini.get(name)?;
        if !yes(child, "MissileSpawn", false) || !yes(child, "Spawned", false) {
            return None;
        }
        let speed = value(child, "Speed", 0).clamp(0, 100) * SCALE / 100;
        let simultaneous = value(owner, "SpawnsNumber", 0);
        let refill = value(owner, "SpawnRegenRate", -1);
        if speed == 0 || !(1..=16).contains(&simultaneous) || !(1..=10000).contains(&refill) {
            return None;
        }
        // Launch pacing and blast settings live in `General` as
        // `<prefix>Type=<child>` with sibling `<prefix>{PauseFrames,TiltFrames,
        // Damage,EliteDamage}` keys. Discover the prefix from the rule layer in
        // sorted key order instead of naming stock launchers. Warhead rows in
        // `CombatDamage` use a possibly shorter prefix (`V3Rocket` -> `V3Warhead`),
        // so accept the longest prefix of it that names a present warhead row.
        let combat = ini.get("CombatDamage");
        for (key, typed) in general {
            if typed != name {
                continue;
            }
            let Some(prefix) = key.strip_suffix("Type").filter(|p| !p.is_empty()) else {
                continue;
            };
            let read = |k: &str| {
                general
                    .get(&format!("{prefix}{k}"))?
                    .parse::<i32>()
                    .ok()
                    .filter(|n| (0..=10000).contains(n))
            };
            let (Some(pause), Some(tilt)) = (read("PauseFrames"), read("TiltFrames")) else {
                continue;
            };
            let warhead = combat.and_then(|combat| {
                (1..=prefix.len())
                    .rev()
                    .filter(|&n| prefix.is_char_boundary(n))
                    .map(|n| &prefix[..n])
                    .find(|w| {
                        combat.contains_key(&format!("{w}Warhead"))
                            || combat.contains_key(&format!("{w}EliteWarhead"))
                    })
            });
            let load = |elite: &str| -> Option<Slot> {
                let wh = warhead?;
                let src = ini.get(
                    ini.get("CombatDamage")?
                        .get(&format!("{wh}{elite}Warhead"))?,
                )?;
                let base = read(&format!("{elite}Damage"))?;
                let fields = src
                    .get("Verses")?
                    .split(',')
                    .map(real)
                    .collect::<Option<Vec<_>>>()?;
                let mut verses = [0; 11];
                if fields.len() != 11 || base <= 0 {
                    return None;
                }
                for (dst, v) in verses.iter_mut().zip(fields) {
                    if !(0.0..=10.0).contains(&v) {
                        return None;
                    }
                    *dst = (1000.0 * v).round() as i32;
                }
                let radius = fixed(src, "CellSpread", SCALE, 0);
                let edge = fixed(src, "PercentAtMax", 100, 100);
                if !(0..=32 * SCALE).contains(&radius) || !(0..=100).contains(&edge) {
                    return None;
                }
                let mut flags = 0;
                for (key, bit) in [
                    ("Radiation", RAD),
                    ("PsychicDamage", PSY),
                    ("Poison", POISON),
                ] {
                    if yes(src, key, false) {
                        flags |= bit;
                    }
                }
                Some(Slot {
                    base,
                    radius,
                    edge,
                    ground: true,
                    flags,
                    verses,
                    ..Default::default()
                })
            };
            return Some(Self {
                kind: name.clone(),
                speed,
                simultaneous,
                prep: pause + tilt,
                refill,
                warheads: [load(""), load("Elite")],
            });
        }
        None
    }
    pub fn blast(&self, veteran: u8, target: &Stats) -> Option<Blast> {
        let slot = self.warheads[usize::from(veteran == 3)]?;
        Some(Blast {
            damage: slot.damage(target),
            radius: slot.radius,
            edge: slot.edge,
        })
    }
    /// A cycle estimate for an uninterrupted, single-rack launch. A unit
    /// with several racks has a salvo envelope, not this sustained rate.
    pub fn cycle(&self, trigger: Slot) -> i32 {
        trigger.reload.max(self.prep + self.refill)
    }
    /// A lower bound on elapsed time from order to the fixed destination.
    /// It does not price turning, accelerating or veering around terrain.
    pub fn earliest(&self, range: i32) -> i32 {
        self.prep + (range.max(0) + self.speed - 1) / self.speed
    }
}

#[derive(Clone, Debug)]
pub(super) struct Fleet {
    child: String,
    passes: i32,
    events: i32,
    refill: i32,
    reload: i32,
    missile: bool,
}
impl Fleet {
    pub(super) fn parse(ini: &Ini, s: &Section) -> Option<Self> {
        let child = s.get("Spawns")?;
        let c = ini.get(child)?;
        if !yes(c, "Spawned", false) {
            return None;
        }
        let passes = value(s, "SpawnsNumber", 0);
        let refill = value(s, "SpawnRegenRate", 0);
        let reload = value(s, "SpawnReloadRate", 0);
        if !(1..=16).contains(&passes)
            || !(1..=10000).contains(&refill)
            || !(0..=10000).contains(&reload)
        {
            return None;
        }
        let missile = yes(c, "MissileSpawn", false);
        let events = if missile {
            1
        } else {
            let w = ini.get(field(c, "Primary"))?;
            let p = ini.get(field(w, "Projectile"))?;
            let wh = ini.get(field(w, "Warhead"))?;
            if value(c, "Ammo", -1) != 1
                || value(w, "Burst", 1) != 1
                || field(wh, "Verses").split(',').count() != 11
            {
                return None;
            }
            if value(p, "ROT", 0) <= 1 && !yes(p, "Inviso", false) {
                5
            } else {
                1
            }
        };
        Some(Self {
            child: child.clone(),
            passes,
            events,
            refill,
            reload,
            missile,
        })
    }
}

/// One rack of fresh children. Does not imply stock, range, flight or a hit.
#[derive(Clone, Copy, Debug)]
pub struct Sortie {
    pub passes: i32,
    pub events_per_pass: i32,
    pub damage: i32,
    pub child_hp: i32,
    pub reload: i32,
    pub refill: i32,
}
impl Sortie {
    /// Upper bound given n surviving passes, capped at one target's health.
    pub fn delivered(&self, n: i32, target_hp: i32) -> i32 {
        self.damage
            .saturating_mul(self.events_per_pass)
            .saturating_mul(n.clamp(0, self.passes))
            .min(target_hp.max(0))
    }
}
impl Book {
    /// Configured missile or returning aircraft, not evidence of live inventory.
    pub fn child_type(&self, code: &str) -> Option<&str> {
        Some(self.fleets.get(code)?.child.as_str())
    }
    pub fn sortie(&self, code: &str, attacker: &Stats, target: &Stats) -> Option<super::Sortie> {
        if !attacker.selected(target)?.spawner || !target.body_known {
            return None;
        }
        let f = self.fleets.get(code)?;
        let child = &self.entries.get(&f.child)?.levels[0];
        if !child.aircraft || !child.body_known {
            return None;
        }
        let damage = if f.missile {
            self.spawn(code)?.blast(attacker.veteran, target)?.damage
        } else {
            let gun = child.selected(target)?;
            if gun.effect != Effect::Damage || gun.base != child.primary.base {
                return None;
            }
            gun.damage(target)
        };
        (damage > 0).then_some(Sortie {
            passes: f.passes,
            events_per_pass: f.events,
            damage,
            child_hp: child.full,
            reload: f.reload,
            refill: f.refill,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const VEHICLE: &str = "[General]\nV3RocketType=CHILD\nV3RocketDamage=200\nV3RocketEliteDamage=400\nV3RocketTiltFrames=60\nV3RocketPauseFrames=0\n[CombatDamage]\nV3Warhead=Splash\nV3EliteWarhead=Big\n[VehicleTypes]\n10=SUPPORT\n[SUPPORT]\nPrimary=Launch\nSpawns=CHILD\nSpawnsNumber=1\nSpawnRegenRate=400\n[Launch]\nDamage=1\nSpawner=yes\nRange=18\nROF=150\n[AircraftTypes]\n2=CHILD\n[CHILD]\nSpawned=yes\nMissileSpawn=yes\nSpeed=15\n[Big]\nVerses=1,1,1,1,1,.7,1,.75,.5,1,0\nCellSpread=2\nPercentAtMax=.5\n[Splash]\nVerses=1,1,1,1,1,.7,1,1,.5,1,0\nCellSpread=1\nPercentAtMax=.25\n";
    #[test]
    fn renamed_spawn_prefix_and_shorter_warhead_prefix_are_derived() {
        let original = crate::rules::tests::compile(VEHICLE);
        let renamed = VEHICLE
            .replace("V3Rocket", "Banana")
            .replace("V3Warhead", "BananaWarhead")
            .replace("V3EliteWarhead", "BananaEliteWarhead");
        let book = crate::rules::tests::compile(&renamed);
        let a = original.spawn("SUPPORT").unwrap();
        let b = book.spawn("SUPPORT").unwrap();
        assert_eq!(b.kind, "CHILD");
        assert_eq!(
            (b.speed, b.simultaneous, b.prep, b.refill),
            (a.speed, a.simultaneous, a.prep, a.refill)
        );
        let tank = book.get("APOC", "vehicle", 0, None);
        assert_eq!(
            b.blast(0, &tank).unwrap().damage,
            a.blast(0, &original.get("APOC", "vehicle", 0, None))
                .unwrap()
                .damage
        );
        // A renamed prefix longer than its `CombatDamage` warhead prefix
        // still resolves to the longest present warhead key prefix.
        let split = crate::rules::tests::compile(&VEHICLE.replace("V3Rocket", "V3RocketMk2"));
        assert_eq!(
            split
                .spawn("SUPPORT")
                .unwrap()
                .blast(0, &tank)
                .unwrap()
                .damage,
            a.blast(0, &original.get("APOC", "vehicle", 0, None))
                .unwrap()
                .damage
        );
    }

    #[test]
    fn missing_spawn_general_keys_produce_no_payload_estimate() {
        for missing in [
            "V3RocketType=CHILD\n",
            "V3RocketPauseFrames=0\n",
            "V3RocketTiltFrames=60\n",
        ] {
            let book = crate::rules::tests::compile(&VEHICLE.replace(missing, ""));
            assert!(
                book.spawn("SUPPORT").is_none(),
                "missing {missing:?} should not parse"
            );
        }
        // Damage keys are optional per warhead slot; removing both still keeps
        // the launcher but yields no payload estimate.
        let bare = VEHICLE
            .replace("V3RocketDamage=200\n", "")
            .replace("V3RocketEliteDamage=400\n", "");
        let book = crate::rules::tests::compile(&bare);
        let rack = book.spawn("SUPPORT").unwrap();
        assert!(rack.blast(0, &book.get("APOC", "", 0, None)).is_none());
    }

    #[test]
    fn launcher_and_payload_are_separate_and_overrideable() {
        let book = crate::rules::tests::compile(VEHICLE);
        let rack = book.spawn("SUPPORT").unwrap();
        let a = book.get("SUPPORT", "vehicle", 0, None);
        let tank = book.get("APOC", "vehicle", 0, None);
        assert_eq!(rack.cycle(a.primary), 460);
        assert_eq!(rack.earliest(11 * SCALE), 135);
        assert_eq!(a.hit(&tank).damage, 0);
        assert_eq!(rack.blast(0, &tank).unwrap().damage, 140);
        assert_eq!(rack.blast(3, &tank).unwrap().at(SCALE * 2), 140);
        let mut wall = tank;
        wall.armor = 8;
        assert_eq!(rack.blast(0, &wall).unwrap().damage, 100);
        let patched =
            crate::rules::tests::compile(&format!("{VEHICLE}[General]\nV3RocketDamage=50\n"));
        assert_eq!(
            patched
                .spawn("SUPPORT")
                .unwrap()
                .blast(0, &wall)
                .unwrap()
                .damage,
            25
        );
    }
    #[test]
    fn unrecognized_rack_incomplete_warhead_or_an_ordinary_weapon_has_no_payload_estimate() {
        for layer in [
            "[CHILD]\nMissileSpawn=no",
            "[Launch]\nSpawner=no",
            "[General]\nV3RocketType=X",
            "[SUPPORT]\nSpawnsNumber=0",
        ] {
            let book = crate::rules::tests::compile(&format!("{VEHICLE}{layer}"));
            assert!(book.spawn("SUPPORT").is_none(), "{layer}");
        }
        let book = crate::rules::tests::compile(&format!("{VEHICLE}[Splash]\nVerses=1,1,1"));
        let rack = book.spawn("SUPPORT").unwrap();
        assert!(rack.blast(0, &book.get("APOC", "", 0, None)).is_none());
    }
}
