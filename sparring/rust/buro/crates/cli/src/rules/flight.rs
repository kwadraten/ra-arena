//! Zero-height estimate in 256ths of a cell. No turning, launch delay,
//! elevation, scatter or terrain collision. Never a confirmation of impact.
use super::*;

#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Flight {
    #[default]
    Unknown,
    Guided,
    Dynamic {
        gravity: f32,
        high: bool,
    },
}

impl Flight {
    pub(super) fn parse(ini: &Ini, s: &Section, p: &Section) -> Self {
        if p.is_empty()
            || yes(p, "Vertical", false)
            || yes(p, "Airburst", false)
            || value(p, "Acceleration", 0) != 0
            || p.contains_key("Trajectory.Type")
            || yes(s, "Spawner", false)
        {
            return Self::Unknown;
        }
        if value(p, "ROT", 0) != 0 {
            return if yes(p, "Arcing", false) {
                Self::Unknown
            } else {
                Self::Guided
            };
        }
        // AudioVisual owns the stock value. General.PhoBos defaults to auto-on.
        let mut g = ini
            .get("AudioVisual")
            .map_or(3., |x| f64::from(value(x, "Gravity", 3)));
        if ini.get("General").is_none_or(|x| yes(x, "Phobos", true))
            && let Some(override_g) = real(field(p, "Gravity"))
        {
            g = override_g
        }
        if yes(p, "Floater", false) {
            g *= 0.5
        }
        if !(0.001..=100000.).contains(&g) {
            return Self::Unknown;
        }
        Self::Dynamic {
            gravity: g as f32,
            high: yes(s, "Lobber", false),
        }
    }
}
impl Slot {
    /// Nominal elapsed frames after launch. ROT=0 recomputes speed from
    /// actual distance. Native table sqrt and discretized contact can differ.
    pub fn flight(&self, distance: i32) -> Option<i32> {
        if !(0..=128 * SCALE).contains(&distance) || self.spawner || self.unused {
            return None;
        }
        if self.inviso {
            return Some(0);
        }
        if self.inaccurate {
            return None;
        }
        let d = f64::from(distance);
        let horizontal = match self.flight_model {
            Flight::Unknown => return None,
            Flight::Guided => f64::from(self.shot_speed),
            Flight::Dynamic { gravity, high } => {
                let gd = f64::from(gravity) * d;
                let speed = (1.2 * gd).sqrt().trunc();
                if self.arcing {
                    let v2 = speed * speed;
                    let disc = v2 * v2 - gd * gd;
                    if disc < 0. {
                        return None;
                    }
                    let root = disc.sqrt();
                    ((v2 + if high { -root } else { root }) * 0.5).sqrt()
                } else {
                    speed
                }
            }
        };
        (horizontal > 0.).then(|| (d / horizontal).ceil().max(1.) as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distance_gravity_and_guidance_use_different_clocks() {
        let shot = |extra: &str| {
            super::super::tests::compile(&format!(
                "[AudioVisual]\nGravity=6\n[Gun]\nSpeed=40\n[P]\nArcing=yes\n{extra}"
            ))
            .get("APOC", "", 0, None)
            .primary
        };
        let arc = shot("");
        // d=1024, launch speed 85, horizontal 74.2. High root horizontal 41.4.
        assert_eq!(arc.flight(1024), Some(14));
        assert_eq!(shot("[Gun]\nLobber=yes").flight(1024), Some(25));
        assert_eq!(shot("Floater=yes").flight(1024), Some(20));
        assert_eq!(shot("Gravity=3").flight(1024), Some(20));
        assert_eq!(
            shot("Gravity=3\n[General]\nPhobos=no").flight(1024),
            Some(14)
        );
        assert_eq!(shot("Gravity=0").flight(1024), None);
        assert_eq!(shot("Arcing=no\nROT=60").flight(1024), Some(11));
        assert_eq!(
            shot("Arcing=no\nROT=60\n[Gun]\nSpeed=100").flight(256),
            Some(2)
        );
        assert_eq!(shot("Inviso=yes").flight(1024), Some(0));
        assert_eq!(shot("Inaccurate=yes").flight(1024), None);
        assert_eq!(arc.flight(-1), None);
        assert_eq!(arc.flight(i32::MAX), None);
        assert_eq!(Slot::default().flight(256), None);
    }
}
