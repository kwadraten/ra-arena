//! A single clock for forecasts and live production. The queue owns
//! receipts and remaining work. A route estimate never reserves a lane.
use super::{Book, Stats};

const STEPS: i32 = 54;

impl Book {
    /// Uninterrupted nominal time in frames. Setup, travel and lack of
    /// power are not included in a full-power planning estimate.
    pub fn duration(&self, s: Stats, facilities: usize) -> Option<i32> {
        let period = period_for(self, s, facilities, (1, 0));
        (period > 0).then_some(period as i32 * STEPS)
    }
}

/// Frames per stage, or zero if a price or a producer is missing.
/// Preserve single precision at each rule multiplier before truncating.
/// For instance 600 credits at 0.7 gives 377 frames before quantization.
pub(crate) fn period_for(
    book: &Book,
    s: Stats,
    facilities: usize,
    (out, drain): (i32, i32),
) -> u32 {
    if facilities == 0 {
        return 0;
    }

    let base = if let Some(t) = s.train_time {
        t
    } else if s.cost_known && book.build_speed > 0 {
        (f64::from(s.price) * f64::from(book.build_speed as f32 / 1000.) * 0.9) as i32
    } else {
        return 0;
    };
    let mut frames = (f64::from(base) * f64::from(s.multiplier as f32 / 1000.)) as i32;
    if out < drain {
        let [penalty, lo, hi] = if book.low_power == [0; 3] {
            [1000, 500, 800]
        } else {
            book.low_power
        };
        let scale = |m: i32| f64::from(m as f32 / 1000.);
        let fraction = out as f64 / drain as f64;
        let speed = (1. - (1. - fraction) * scale(penalty))
            .max(scale(lo))
            .min(scale(hi))
            .max(0.01);
        frames = (f64::from(frames) / speed) as i32;
    }
    if book.multi > 0 {
        for _ in 1..facilities.min(256) {
            let next = (f64::from(frames) * f64::from(book.multi as f32 / 1000.)) as i32;
            if next == frames {
                break;
            }
            frames = next;
        }
    }
    (frames / STEPS).clamp(1, 255) as u32
}

#[cfg(test)]
mod tests {
    use super::{STEPS, period_for};

    #[test]
    fn nominal_and_live_clocks_agree_at_stage_boundaries() {
        let book = crate::rules::tests::compile(
            "[General]\nBuildSpeed=.7\nMultipleFactory=.85\n[VehicleTypes]\n11=CAR\n[CAR]\nCost=600",
        );
        let unit = book.get("CAR", "vehicle", 0, None);
        assert_eq!(book.duration(unit, 1), Some(324));
        assert_eq!(book.duration(unit, 2), Some(270));
        assert_eq!(book.duration(unit, 0), None);
        for cost in [99, 100, 500, 599, 600, 601, 700, 900, 1200, 3500] {
            for sites in [1, 2, 3, 4, 8, 16, 40] {
                let mut s = unit;
                s.price = cost;
                assert_eq!(
                    book.duration(s, sites),
                    Some(period_for(&book, s, sites, (200, 200)) as i32 * STEPS)
                );
            }
        }

        let mut unknown = unit;
        unknown.cost_known = false;
        assert_eq!(book.duration(unknown, 1), None);
        unknown.train_time = Some(378);
        assert_eq!(book.duration(unknown, 1), Some(378));
        assert_eq!(period_for(&book, unknown, 1, (0, 100)), 14);
    }
}
