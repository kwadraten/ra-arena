//! Estimate changes in the observed infantry mass, not production events.
//! Only compare counts while scouts keep the yard and a production site
//! in view. A newly revealed crowd or a changed yard starts a fresh sample.
use super::Cell;

const WINDOW: u32 = 256;
const GAP: u32 = 96;
const MAX_RATE: u32 = 32; // infantry per 1024 frames, limits sudden reveals

#[derive(Debug, Default)]
pub(super) struct Tempo {
    anchor: Option<Cell>,
    start: u32,
    last: u32,
    count: usize,
    rate: Option<u32>,
}

impl Tempo {
    pub(super) fn sample(&mut self, frame: u32, anchor: Option<Cell>, count: usize) -> Option<u32> {
        let Some(anchor) = anchor else {
            *self = Self::default();
            return None;
        };
        if self.anchor != Some(anchor) || frame < self.last || frame - self.last > GAP {
            *self = Self {
                anchor: Some(anchor),
                start: frame,
                last: frame,
                count,
                rate: None,
            };
            return None;
        }
        if frame == self.last {
            return self.rate;
        }
        self.last = frame;
        let dt = frame - self.start;
        if dt >= WINDOW {
            let gain = count.saturating_sub(self.count).min(512) as u32;
            let rate = ((gain * 1024 + dt / 2) / dt).min(MAX_RATE);
            // Half weight on the latest complete interval.
            self.rate = Some(self.rate.map_or(rate, |r| (r + rate) / 2));
            self.start = frame;
            self.count = count;
        }
        self.rate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_existing_crowd_is_not_a_production_burst() {
        let mut tempo = Tempo::default();
        let seat = Some(Cell(10, 20));
        for frame in (0..256).step_by(64) {
            assert_eq!(tempo.sample(frame, seat, 30), None, "frame={frame}");
        }
        assert_eq!(tempo.sample(256, seat, 34), Some(16));
        assert_eq!(tempo.sample(256, seat, 80), Some(16), "duplicate");
        for frame in (320..512).step_by(64) {
            tempo.sample(frame, seat, 34);
        }
        assert_eq!(
            tempo.sample(512, seat, 31),
            Some(8),
            "shrinkage isn't negative recruitment"
        );
    }

    #[test]
    fn lost_sight_relocation_and_time_reset_discard_the_old_interval() {
        let mut tempo = Tempo::default();
        let seat = Some(Cell(10, 20));
        for f in (0..=256).step_by(64) {
            tempo.sample(f, seat, 1);
        }
        assert_eq!(tempo.sample(272, seat, 1), Some(0));
        assert_eq!(tempo.sample(288, None, 1), None);
        assert_eq!(tempo.sample(304, seat, 50), None, "regain is not growth");
        assert_eq!(tempo.sample(800, seat, 50), None);
        for f in (864..1056).step_by(64) {
            tempo.sample(f, seat, 50);
        }
        assert_eq!(tempo.sample(1056, seat, 100), Some(32));
        assert_eq!(tempo.sample(1072, Some(Cell(20, 20)), 5), None);
        assert_eq!(tempo.sample(0, Some(Cell(20, 20)), 8), None);
    }
}
