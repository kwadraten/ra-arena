//! Ground-impact marking, distinct from a warhead's direct Tiberium damage.
//! Only the ordinary primary slot on a predictable vehicle is used here.
use super::*;

pub(super) fn expected(ini: &Ini, art: &Ini, weapon: &str, owner: Stats) -> u8 {
    let shot = owner.primary;
    if owner.gunner
        || owner.air
        || owner.mode.gattling
        || shot.effect != Effect::Damage
        || shot.base <= 0
        || shot.reload <= 0
        || shot.range <= 0
        || !shot.ground
        || shot.inaccurate
        || shot.suicide
        || shot.spawner
        || shot.radius > 384
        || shot.rad_level > 0
        || shot.sonic
    {
        return 0;
    }
    let Some(wh) = ini.get(weapon).and_then(|s| ini.get(field(s, "Warhead"))) else {
        return 0;
    };
    if [
        "EMEffect",
        "AnimList.PickRandom",
        "AnimList.CreateAll",
        "AnimList.ScatterMax",
    ]
    .iter()
    .any(|&k| yes(wh, k, false) || value(wh, k, 0) > 0)
    {
        return 0;
    }
    let band = scaled(shot.base, owner.firepower) as usize / 25;
    let mut chosen = None;
    for (i, name) in field(wh, "AnimList")
        .split(',')
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .take(256)
        .enumerate()
    {
        chosen = Some(name);
        if i == band {
            break;
        }
    }
    let Some(mark) = chosen.and_then(|name| art.get(name)) else {
        return 0;
    };
    if !yes(mark, "Crater", false) {
        0
    } else if yes(mark, "Scorch", false) {
        3
    } else {
        6
    }
}
impl Book {
    /// Expected removed overlay steps per direct successful impact, not a promise.
    pub fn ore_removal(&self, o: Object) -> u8 {
        if o.category != "vehicle" {
            return 0;
        }
        let i = match num(o.raw, "veterancy").unwrap_or(0) {
            0 => 0,
            1 => 1,
            3 => 2,
            _ => return 0,
        };
        self.entries.get(o.code).map_or(0, |e| e.craters[i])
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn crater_mark_depends_on_damage_band_art_and_current_rank() {
        let mut i = Ini::new();
        let mut art = Ini::new();
        merge(&mut i,b"[General]\nBuildSpeed=.7\n[InfantryTypes]\n0=I\n[AircraftTypes]\n0=F\n[BuildingTypes]\n0=B0\n[VehicleTypes]\n0=T\n[T]\nPrimary=A\nElitePrimary=B\n[A]\nDamage=49\nRange=5\nROF=35\nWarhead=WH\n[B]\nDamage=50\nRange=5\nROF=35\nWarhead=WH\n[WH]\nAnimList=Smoke,Rock,Burst\nTiberium=yes").unwrap();
        merge(
            &mut art,
            b"[Rock]\nCrater=yes\n[Burst]\nScorch=yes\nCrater=yes",
        )
        .unwrap();
        let check = |i: &Ini, a: &Ini, rank| {
            let v = json!({"veterancy":rank});
            let o = Object {
                id: "a",
                code: "T",
                pos: Cell(5, 5),
                category: "vehicle",
                hp: None,
                raw: &v,
            };
            Book::compile(i, a).unwrap().ore_removal(o)
        };
        assert_eq!(check(&i, &art, 0), 6);
        assert_eq!(check(&i, &art, 3), 3);
        assert_eq!(check(&i, &Ini::new(), 0), 0);
        merge(&mut i, b"[A]\nDamage=24").unwrap();
        assert_eq!(check(&i, &art, 0), 0);
        merge(&mut i, b"[A]\nDamage=125\n[WH]\nTiberium=no").unwrap();
        assert_eq!(check(&i, &art, 0), 3);
        merge(&mut i, b"[WH]\nEMEffect=yes").unwrap();
        assert_eq!(check(&i, &art, 0), 0);
    }
}
