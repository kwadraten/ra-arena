// Generated from protocol/transport/scenario.toml and protocol/messages.toml. Do not edit.
pub(crate) const DEFENSE_VERSION: u8 = 1;
pub(crate) const STAGED_VERSION: u8 = 2;
pub(crate) const MAX_STAGES: usize = 8;
pub(crate) const MAX_GOALS: usize = 8;
pub(crate) const MAX_DEADLINE_FRAME: u64 = 216000;
pub(crate) const MAX_COORDINATE: u16 = 511;

pub(crate) fn valid_shape(version: u8, phase: bool, stages: usize) -> bool {
    (version == DEFENSE_VERSION && stages == 0)
        || (version == STAGED_VERSION && !phase && (1..=MAX_STAGES).contains(&stages))
}

pub(crate) fn valid_boundary(frame: u64, deadline: u64, interval: u64) -> bool {
    interval > 0 && (frame == deadline || frame.is_multiple_of(interval))
}
