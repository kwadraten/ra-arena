//! Loss to one visible weapon on an outbound leg and its return.
//! No guessed future targets, airframe sharing or kill credit.
use super::{Cell, Stats, air_defence, distance_to_path};
use crate::{
    ballistics::{approach_delay, sustained},
    rules::Book,
    strategic::point,
};
use buro_search::{Hit, SCALE};

pub(super) struct Leg {
    from: Cell,
    to: Cell,
    length: i32,
}

impl Leg {
    pub(super) fn new(from: Cell, to: Cell) -> Self {
        Self {
            from,
            to,
            length: point(from).distance(point(to)),
        }
    }

    /// Intersect the segment with the active gun's disk. Distances to
    /// both ends are treated alike, including a leg starting inside it.
    /// Return leptons. A tangent still gets the opening volley below.
    fn inside(&self, gun: Cell, range: i32) -> i32 {
        if self.length == 0 || range <= 0 {
            return 0;
        }
        let v = (
            i64::from(self.to.0 - self.from.0),
            i64::from(self.to.1 - self.from.1),
        );
        let g = (
            i64::from(gun.0 - self.from.0),
            i64::from(gun.1 - self.from.1),
        );
        let sq = i64::from(self.from.d(self.to));
        let scale = i64::from(SCALE);
        let cross = g.0 * v.1 - g.1 * v.0;
        let height2 = cross.pow(2) * scale.pow(2) / sq;
        let chord2 = i64::from(range).pow(2) - height2;
        if chord2 <= 0 {
            return 0;
        }
        let half = (chord2 - 1).isqrt() + 1;
        let length = i64::from(self.length);
        let projection = g.0 * v.0 + g.1 * v.1;
        let outside = |dot: i64| (dot * length / sq - half).max(0);
        (length - outside(projection) - outside(sq - projection)).max(0) as i32
    }

    /// A fast rotating gun can keep a burst on a slow target as it turns.
    /// Allow two order intervals of lateral movement after acquisition,
    /// bounded by sight and the duration of a central pass. No extra range
    /// to acquire a target outside the real firing circle.
    fn tracked(
        &self,
        at: Cell,
        guard: &Stats,
        flyer: &Stats,
        reach: i32,
        speed: i32,
    ) -> (i32, i32) {
        let direct = self.inside(at, reach);
        if reach <= 0
            || guard.building
            || !guard.gattling()
            || guard.speed * 2 < speed
            || guard.sight * SCALE <= reach
            || !guard.selected(flyer).is_some_and(|s| guard.mobile(s, true))
            || direct == 0 && !distance_to_path(at, self.from, self.to, reach / SCALE)
        {
            return (direct, direct);
        }
        let band = (reach + 32 * guard.speed).min(guard.sight * SCALE);
        (direct, self.inside(at, band).min(2 * reach).max(direct))
    }

    pub(super) fn round_trip(
        &self,
        book: &Book,
        code: &str,
        at: Cell,
        guard: &Stats,
        flyer: &Stats,
    ) -> i64 {
        let radius = air_defence(*guard);
        if radius == 0 || !distance_to_path(at, self.from, self.to, radius) {
            return 0;
        }
        let hit = guard.hit(flyer);
        let salvo = sustained(hit, 0);
        if salvo.damage == 0 || salvo.reload == 0 {
            return 0;
        }
        let cold =
            |frames: u32| 2 * i64::from(frames.div_ceil(salvo.reload)) * i64::from(salvo.damage);
        let Some(speed) = flyer.cruise() else {
            // A missing flight profile cannot establish a safe tangent.
            let distance = self.length.min(2 * radius * SCALE);
            return cold(approach_delay(distance, flyer.speed).max(1) as u32);
        };
        let price = |distance| {
            let frames = approach_delay(distance, speed).max(1) as u32;
            if guard.gattling()
                && let Some(heated) = heated_loss(book, code, guard, flyer, hit, frames)
            {
                heated
            } else {
                cold(frames) * weight(guard, flyer, hit)
            }
        };
        // Price each shot clock first. A fast escort can stay with the
        // column or follow the flight. A slower one may cut the turn
        // for part of the pass, without taking away a stationary shot.
        // Weight is expressed in fifths of the final loss.
        let (fixed, follow) = self.tracked(at, guard, flyer, hit.range, speed);
        let base = price(fixed);
        if follow == fixed {
            (base + 4) / 5
        } else if guard.speed < 2 * speed {
            ((base + 4) / 5).max((2 * price(follow) + 14) / 15)
        } else {
            (base + price(follow) + 9) / 10
        }
    }
}

// In fifths, rounded once per crossing. For scattered blasts the centre
// transit drills lost 41–48% of full damage. Keep a margin above them.
fn weight(guard: &Stats, flyer: &Stats, hit: Hit) -> i64 {
    if hit.splash > 0 && guard.selected(flyer).is_some_and(|s| s.inaccurate) {
        3
    } else {
        5
    }
}

/// No observed heat or guaranteed lock through the turnaround. Price each
/// leg cold, charging only inside a common firing band. A new stage changes
/// the next burst, never the reload already incurred by the previous one.
fn heated_loss(
    book: &Book,
    code: &str,
    guard: &Stats,
    flyer: &Stats,
    cold: Hit,
    frames: u32,
) -> Option<i64> {
    let starts = book.stage_times(code, guard)?;
    if cold.min > 0 || frames <= *starts.get(1)? {
        return None;
    }
    let mut next = 0u32;
    let mut loss = 0i64;
    for (stage, &start) in starts.iter().enumerate() {
        let gun = book.stage(code, *guard, stage as u8);
        let hit = gun.hit(flyer);
        let salvo = sustained(hit, 0);
        if hit.range != cold.range || hit.min > 0 || salvo.damage == 0 || salvo.reload == 0 {
            return None;
        }
        let end = starts.get(stage + 1).copied().unwrap_or(frames).min(frames);
        let first = next.max(start);
        let rounds = end.saturating_sub(first).div_ceil(salvo.reload);
        loss += i64::from(rounds) * i64::from(salvo.damage) * weight(&gun, flyer, hit);
        next = first + rounds * salvo.reload;
    }
    Some(2 * loss)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
    fn stock_flight_corridors_match_the_rules_and_separate_the_two_flanks() {
        let Some(file) = std::env::var_os("BURO_RULES_INI") else {
            eprintln!("SKIP missing BURO_RULES_INI");
            return;
        };
        let b = crate::rules::Book::load(
            &crate::rules::Sources {
                base: Some(file.into()),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        let get = |id| b.get(id, "vehicle", 0, None);
        let track = Leg::new(Cell(36, 75), Cell(56, 75));
        let disk = get("DISK");
        let blimp = get("ZEP");
        assert_eq!(disk.cruise(), Some(16));
        assert_eq!(blimp.cruise(), Some(5));
        let hit = |code, offset, flyer| {
            track.round_trip(&b, code, Cell(46, 75 + offset), &get(code), flyer)
        };
        for (code, round_trip) in [("HTK", 546), ("FV", 272), ("YTNK", 780)] {
            assert_eq!(hit(code, 0, &disk), round_trip, "{code}");
            assert_eq!(hit(code, 16, &disk), 0, "{code}");
        }
        assert_eq!(hit("HTK", 0, &blimp), 1722);
        assert_eq!(hit("HTK", 9, &disk), 252);
        assert_eq!(hit("YTNK", 9, &disk), 48);
        assert_eq!(hit("YTNK", 8, &disk), 320);
        assert_eq!(hit("YTNK", 7, &disk), 400);
        assert_eq!(hit("YTNK", 6, &disk), 520);
        assert_eq!(hit("YTNK", 0, &blimp), 3388);
        assert_eq!(hit("YTNK", 6, &blimp), 2524);
        assert_eq!(hit("YTNK", 7, &blimp), 1828);
        assert_eq!(hit("YTNK", 8, &blimp), 1036);
        assert_eq!(hit("YTNK", 9, &blimp), 28);
        for (flyer, damage) in [(&disk, [24, 30, 40]), (&blimp, [14, 18, 24])] {
            for (i, reload) in [20, 12, 8].into_iter().enumerate() {
                let gun = b.stage("YTNK", get("YTNK"), i as u8);
                let salvo = sustained(gun.hit(flyer), 0);
                assert_eq!(
                    (salvo.damage, salvo.reload),
                    (damage[i], reload),
                    "stage={i}"
                );
            }
        }
        for (rank, expected) in [(0, [0, 200, 400]), (1, [0, 200, 400]), (3, [0, 100, 200])] {
            let gun = b.get("YTNK", "vehicle", rank, None);
            assert_eq!(
                b.stage_times("YTNK", &gun),
                Some(expected.as_slice()),
                "rank={rank}"
            );
        }
    }

    #[test]
    fn clip_at_either_endpoint_and_price_only_the_exposed_part() {
        let start = Cell(10, 10);
        let end = Cell(30, 10);
        for (a, b) in [(start, end), (end, start)] {
            let line = Leg::new(a, b);
            for (p, cells) in [
                (Cell(20, 10), 10),
                (Cell(20, 13), 8),
                (Cell(20, 15), 0),
                (Cell(20, 18), 0),
                (start, 5),
                (end, 5),
                (Cell(8, 10), 3),
                (Cell(38, 10), 0),
            ] {
                assert_eq!(line.inside(p, 5 * SCALE), cells * SCALE, "{p:?}");
            }
            assert_eq!(line.inside(Cell(19, 10), 14 * SCALE), 20 * SCALE);
        }
        assert_eq!(Leg::new(start, start).inside(start, 9 * SCALE), 0);
        let g = Cell(17, 11);
        let end = Cell(30, 20);
        assert_eq!(
            Leg::new(start, end).inside(g, 7 * SCALE),
            Leg::new(end, start).inside(g, 7 * SCALE)
        );
    }

    #[test]
    fn jumpjet_cruise_and_the_selected_anti_air_weapon_govern_exposure() {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=GUARD\n2=JET\n3=OLD\n4=ARC\n\
             [GUARD]\nPrimary=Ground\nSecondary=Sky\nStrength=300\nArmor=light\n\
             [ARC]\nPrimary=Scatter\nStrength=300\nArmor=light\n\
             [JET]\nSpeed=15\nJumpjetSpeed=16\nBalloonHover=yes\nStrength=600\nArmor=light\n\
             [OLD]\nSpeed=15\nBalloonHover=yes\nStrength=600\nArmor=light\n\
             [Ground]\nDamage=200\nROF=5\nRange=13\nProjectile=Shell\nWarhead=Blast\n\
             [Sky]\nDamage=30\nROF=25\nRange=10\nProjectile=Guided\nWarhead=Blast\n\
             [Scatter]\nDamage=30\nROF=25\nRange=10\nProjectile=Flake\nWarhead=Blast\n\
             [Guided]\nAA=yes\nAG=no\n[Flake]\nAA=yes\nAG=no\nInaccurate=yes\n\
             [Shell]\nAA=no\nAG=yes\n[Blast]\nCellSpread=1\nVerses=100%,100%,100%,100%,100%,100%",
        );
        let get = |code| book.get(code, "vehicle", 0, None);
        let (jet, old, gun, scatter) = (get("JET"), get("OLD"), get("GUARD"), get("ARC"));
        assert_eq!(
            (jet.speed, jet.cruise(), old.cruise()),
            (38, Some(16), None)
        );
        let track = Leg::new(Cell(10, 10), Cell(30, 10));
        let center = Cell(20, 10);
        assert_eq!(
            track.round_trip(&book, "GUARD", center, &gun, &jet),
            13 * 60
        );
        assert_eq!(
            track.round_trip(&book, "ARC", center, &scatter, &jet),
            13 * 36
        );
        assert_eq!(track.round_trip(&book, "GUARD", center, &gun, &old), 6 * 60);
        assert_eq!(
            track.round_trip(&book, "GUARD", Cell(20, 16), &gun, &jet),
            11 * 60
        );
        assert_eq!(
            track.round_trip(&book, "GUARD", Cell(20, 20), &gun, &jet),
            60
        );
        assert_eq!(
            track.round_trip(&book, "GUARD", Cell(20, 22), &gun, &jet),
            0
        );
        assert_eq!(
            Leg::new(center, center).round_trip(&book, "GUARD", center, &gun, &jet),
            60
        );
    }

    fn rotary(change: &str) -> Book {
        crate::rules::tests::compile(&format!(
            "[VehicleTypes]\n10=ROTOR\n11=AIR\n12=HEAVIER\n13=OLD\n\
             [AIR]\nSpeed=15\nJumpjetSpeed=16\nBalloonHover=yes\nStrength=600\nArmor=light\n\
             [HEAVIER]\nSpeed=15\nJumpjetSpeed=16\nBalloonHover=yes\nStrength=600\nArmor=medium\n\
             [OLD]\nSpeed=15\nBalloonHover=yes\nStrength=600\nArmor=light\n\
             [ROTOR]\nTurretCount=1\nWeaponCount=6\nWeaponStages=3\nIsGattling=yes\n\
             Weapon1=Gun\nWeapon2=Cold\nWeapon3=Gun\nWeapon4=Warm\nWeapon5=Gun\nWeapon6=Hot\n\
             EliteWeapon4=Veteran\nRateUp=2\nStage1=40\nStage2=100\nStage3=120\n\
             EliteStage1=20\nEliteStage2=48\nEliteStage3=120\n\
             [Cold]\nDamage=10\nRange=10\nBurst=2\nROF=8\nProjectile=Sky\nWarhead=Wind\n\
             [Warm]\nDamage=30\nRange=10\nROF=14\nProjectile=Sky\nWarhead=Wind\n\
             [Veteran]\nDamage=60\nRange=10\nROF=14\nProjectile=Sky\nWarhead=Wind\n\
             [Hot]\nDamage=40\nRange=10\nROF=10\nProjectile=Sky\nWarhead=Wind\n\
             [Sky]\nAA=yes\nAG=no\n[Wind]\nVerses=100%,100%,100%,100%,50%\n{change}"
        ))
    }

    fn pass(book: &Book, length: i32, rank: i32, target: &str) -> i64 {
        let start = Cell(8, 8);
        let gun = book.get("ROTOR", "vehicle", rank, None);
        let flyer = book.get(target, "vehicle", 0, None);
        Leg::new(start, Cell(8 + length, 8)).round_trip(book, "ROTOR", start, &gun, &flyer)
    }

    #[test]
    fn hot_barrels_keep_the_previous_bursts_reload_across_stages() {
        let b = rotary("");
        // One cell = 16 frames. Stage starts 0/20/50. The first burst
        // repeats at 12, then warm shots at 24/38 and hot shots at 52/62.
        for (cells, expected) in [(0, 40), (1, 80), (2, 140), (3, 200), (4, 360)] {
            assert_eq!(pass(&b, cells, 0, "AIR"), expected, "cells={cells}");
        }
        assert_eq!(
            pass(&b, 4, 1, "HEAVIER"),
            180,
            "same clock, different armour"
        );
        // Elite: ticks 0, 12, 26, one shot in each stage.
        assert_eq!(pass(&b, 2, 3, "AIR"), 2 * (20 + 60 + 40));
        for (threshold, expected) in [(48, 140), (49, 120)] {
            let b = rotary(&format!("[ROTOR]\nStage1={threshold}"));
            assert_eq!(pass(&b, 2, 0, "AIR"), expected, "threshold={threshold}");
        }
    }

    #[test]
    fn tracking_requires_a_live_firing_band_speed_sight_and_a_mobile_weapon() {
        let leg = Leg::new(Cell(0, 2), Cell(30, 2));
        let gun = Cell(15, 12);
        let hit = |change: &str, at: Cell| {
            let b = rotary(change);
            let g = b.get("ROTOR", "vehicle", 0, None);
            let f = b.get("AIR", "vehicle", 0, None);
            leg.round_trip(&b, "ROTOR", at, &g, &f)
        };
        let fast = "[ROTOR]\nSpeed=14\nSight=12";
        let tracked = hit(fast, gun);
        assert!(tracked > 40);
        let steady = "[ROTOR]\nSpeed=11\nSight=12";
        assert!(hit(steady, gun) > 40);
        assert_eq!(hit(steady, Cell(15, 13)), 40, "must first acquire");
        assert_eq!(hit(steady, Cell(15, 2)), hit("", Cell(15, 2)));
        assert_eq!(hit(fast, Cell(15, 13)), 40, "out of reach");
        assert_eq!(hit(fast, Cell(15, 2)), hit("", Cell(15, 2)), "central pass");
        for change in [
            "[ROTOR]\nSpeed=14\nSight=10",
            "[ROTOR]\nSpeed=3\nSight=12",
            "[ROTOR]\nSpeed=14\nSight=12\nMobileFire=no",
            "[ROTOR]\nSpeed=14\nSight=12\n[Cold]\nFireWhileMoving=no",
        ] {
            assert_eq!(hit(change, gun), 40, "{change}");
        }
    }

    #[test]
    fn incomplete_heating_rules_preserve_the_cold_estimate() {
        for change in [
            "[ROTOR]\nRateUp=0",
            "[ROTOR]\nRateUp=2147483647",
            "[ROTOR]\nStage2=",
            "[ROTOR]\nStage1=101",
            "[ROTOR]\nWeapon4=none",
            "[Warm]\nRange=9",
            "[ROTOR]\nWeaponCount=4",
        ] {
            let b = rotary(change);
            assert_eq!(pass(&b, 4, 0, "AIR"), 240, "{change}");
        }
        let b = rotary("[ROTOR]\nEliteStage1=");
        assert_eq!(pass(&b, 4, 3, "AIR"), 240, "no invented elite schedule");
        assert_eq!(pass(&b, 4, 0, "AIR"), 360, "rookie data intact");
        assert_eq!(pass(&b, 4, 0, "OLD"), 120, "unknown cruise profile");
        let b = rotary("[ROTOR]\nRateUp=100");
        assert_eq!(
            pass(&b, 1, 0, "AIR"),
            120,
            "two promotions do not reset a single reload"
        );
        assert_eq!(
            b.stage_times("ROTOR", &b.get("ROTOR", "vehicle", 0, None)),
            Some([0, 1, 2].as_slice())
        );
    }

    #[test]
    fn a_fixed_emplacement_cannot_import_the_vehicle_charge_clock() {
        let b = rotary(
            "[BuildingTypes]\n4=POST\n[POST]\nTurretCount=1\nWeaponCount=4\n\
                        WeaponStages=2\nIsGattling=yes\nWeapon1=Gun\nWeapon2=Cold\n\
                        Weapon3=Gun\nWeapon4=Hot\nRateUp=2\nStage1=40\nStage2=100",
        );
        let gun = b.get("POST", "building", 0, None);
        let flyer = b.get("AIR", "vehicle", 0, None);
        assert!(gun.gattling() && b.stage_times("POST", &gun).is_none());
        let start = Cell(8, 8);
        assert_eq!(
            Leg::new(start, Cell(12, 8)).round_trip(&b, "POST", start, &gun, &flyer),
            240
        );
    }
}
