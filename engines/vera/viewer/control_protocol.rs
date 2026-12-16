//! Arena's JSON-lines control wire format and video sampling policy.
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{ffi::OsString, path::PathBuf};

/// Arena seats are numbered 1..=8 (the host's `MAX_SEATS`).
pub const MAX_SEAT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution(pub u32, pub u32);

impl Resolution {
    pub const DEFAULT: Self = Self(1280, 960);

    pub fn parse(text: &str) -> Result<Self> {
        let (w, h) = text
            .split_once(['x', 'X'])
            .context("resolution must be WxH")?;
        let (w, h) = (w.parse()?, h.parse()?);
        ensure!(
            (320..=4096).contains(&w) && (240..=4096).contains(&h),
            "resolution must be between 320x240 and 4096x4096"
        );
        Ok(Self(w, h))
    }
}

pub struct Options {
    pub channel: OsString,
    pub retail: PathBuf,
    pub replay: Option<PathBuf>,
    pub offscreen: bool,
    pub resolution: Resolution,
    pub lock_view: Option<usize>,
    pub display_colors: Vec<(String, String)>,
}

impl Options {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self> {
        let channel = args
            .next()
            .context("--arena-control needs stdin or a pipe path")?;
        let (mut retail, mut replay, mut resolution) = (None, None, None);
        let mut offscreen = false;
        let mut lock_view = None;
        let mut display_colors: Vec<(String, String)> = Vec::new();
        while let Some(flag) = args.next() {
            match flag.to_str() {
                Some("--ra2-dir") if retail.is_none() => {
                    retail = Some(PathBuf::from(
                        args.next().context("--ra2-dir needs a directory")?,
                    ));
                }
                Some("--arena-replay") if replay.is_none() => {
                    replay = Some(PathBuf::from(
                        args.next().context("--arena-replay needs a file")?,
                    ));
                }
                Some("--offscreen") if !offscreen => offscreen = true,
                Some("--replay-color") => {
                    let value = args.next().context("--replay-color needs PLAYER=COLOR")?;
                    let (player, color) = value
                        .to_str()
                        .and_then(|value| value.rsplit_once('='))
                        .context("--replay-color needs PLAYER=COLOR")?;
                    let (player, color) = (player.trim(), color.trim());
                    ensure!(
                        !player.is_empty() && !color.is_empty(),
                        "--replay-color needs PLAYER=COLOR"
                    );
                    ensure!(
                        !display_colors.iter().any(|(name, _)| name.eq_ignore_ascii_case(player)),
                        "duplicate --replay-color player {player:?}"
                    );
                    display_colors.push((player.to_owned(), color.to_owned()));
                }
                Some("--lock-view") if lock_view.is_none() => {
                    lock_view = Some(
                        args.next()
                            .as_deref()
                            .and_then(|n| n.to_str())
                            .and_then(|n| n.parse::<usize>().ok())
                            .filter(|seat| (1..=MAX_SEAT).contains(seat))
                            .with_context(|| format!("--lock-view needs seat 1..{MAX_SEAT}"))?,
                    );
                }
                Some("--resolution") if resolution.is_none() => {
                    let text = args.next().context("--resolution needs WxH")?;
                    resolution = Some(Resolution::parse(
                        text.to_str().context("invalid resolution")?,
                    )?);
                }
                _ => anyhow::bail!("unknown or duplicate control option {flag:?}"),
            }
        }
        Ok(Self {
            channel,
            retail: retail.context("--ra2-dir is required")?,
            replay,
            offscreen,
            resolution: resolution.unwrap_or(Resolution::DEFAULT),
            lock_view,
            display_colors,
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Open {
        replay: PathBuf,
        resolution: Option<String>,
    },
    Seek {
        frame: u64,
    },
    Step {
        frames: i64,
    },
    View {
        player: Player,
    },
    Camera {
        cell: Option<[u16; 2]>,
        follow_unit: Option<u64>,
        zoom: Option<f32>,
        pan: Option<[f32; 2]>,
        home: Option<bool>,
        blend: Option<CellBlend>,
    },
    VideoMeta {},
    VideoProbe {},
    VideoProject {
        #[serde(default)]
        points: Vec<[i32; 3]>,
        #[serde(default)]
        units: Vec<u64>,
    },
    Overlay {
        info: Option<bool>,
        sidebar: Option<bool>,
    },
    Render {
        format: Format,
        path: Option<PathBuf>,
        hash: Option<bool>,
    },
    Play {
        fps: u32,
        until_frame: u64,
        out: String,
    },
    Status {},
    Quit {},
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellBlend {
    pub from: [u16; 2],
    pub to: [u16; 2],
    pub amount: f32,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum Player {
    Seat(usize),
    Name(String),
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Png,
    Raw,
}

pub fn parse_line(line: &[u8]) -> (Value, Result<Command>) {
    let mut value: Value = match serde_json::from_slice(line) {
        Ok(value) => value,
        Err(error) => return (Value::Null, Err(error.into())),
    };
    let Some(id) = value.as_object_mut().and_then(|obj| obj.remove("id")) else {
        return (Value::Null, Err(anyhow::anyhow!("missing request id")));
    };
    (id, serde_json::from_value(value).map_err(Into::into))
}

pub fn sample_frames(
    start: u64,
    end: u64,
    tick_hz: u32,
    fps: u32,
) -> Result<impl Iterator<Item = u64>> {
    ensure!(
        (1..=240).contains(&fps) && tick_hz != 0,
        "fps must be in 1..=240"
    );
    let count = end
        .checked_sub(start)
        .context("until_frame precedes the current frame")?;
    let count = u128::from(count) * u128::from(fps);
    let count = count.div_ceil(u128::from(tick_hz));
    let count = u64::try_from(count).context("video frame count overflow")?;
    Ok((0..count)
        .map(move |i| start + (u128::from(i) * u128::from(tick_hz) / u128::from(fps)) as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_replay_colors_and_rejects_duplicate_players() {
        let parse = |first, second| {
            Options::parse(
                [
                    "stdin",
                    "--ra2-dir",
                    "retail",
                    "--replay-color",
                    first,
                    "--replay-color",
                    second,
                ]
                .into_iter()
                .map(OsString::from),
            )
        };
        assert_eq!(
            parse(" Bot=One = Green ", "Bot Two=Orange").unwrap().display_colors,
            [
                ("Bot=One".to_owned(), "Green".to_owned()),
                ("Bot Two".to_owned(), "Orange".to_owned()),
            ]
        );
        assert!(matches!(
            parse("Bot=Green", " bOT =Orange"),
            Err(error) if error.to_string().contains("duplicate")
        ));
        assert!(parse("Bot=Green", "Other= ").is_err());
    }

    #[test]
    fn preserves_id_on_typed_error_and_parses_valid_command() {
        let (id, cmd) = parse_line(br#"{"id":42,"cmd":"seek","frame":-1}"#);
        assert_eq!(id, 42);
        assert!(cmd.is_err());
        let (id, cmd) = parse_line(br#"{"id":"s","cmd":"step","frames":-21}"#);
        assert_eq!(id, "s");
        assert!(matches!(cmd.unwrap(), Command::Step { frames: -21 }));
        assert!(parse_line(br#"{"cmd":"status"}"#).1.is_err());
        assert!(
            parse_line(br#"{"id":1,"cmd":"seek","frame":1,"typo":true}"#)
                .1
                .is_err()
        );
        assert!(
            parse_line(br#"{"id":1,"cmd":"status","typo":true}"#)
                .1
                .is_err()
        );
    }

    #[test]
    fn sampling_is_half_open_and_rational() {
        let frames: Vec<_> = sample_frames(1500, 1650, 45, 30).unwrap().collect();
        assert_eq!(frames.len(), 100);
        assert_eq!(&frames[..5], &[1500, 1501, 1503, 1504, 1506]);
        assert_eq!(frames[99], 1648);
        assert_eq!(
            sample_frames(8, 9, 15, 30).unwrap().collect::<Vec<_>>(),
            [8, 8]
        );
        assert!(sample_frames(9, 8, 45, 30).is_err());
        assert!(Resolution::parse("99999x1080").is_err());
    }

    #[test]
    fn parses_video_camera_and_strict_view_lock() {
        let (_, camera) = parse_line(
            br#"{"id":1,"cmd":"camera","blend":{"from":[4,5],"to":[6,7],"amount":0.25}}"#,
        );
        assert!(matches!(
            camera.unwrap(),
            Command::Camera {
                blend: Some(CellBlend {
                    from: [4, 5],
                    to: [6, 7],
                    amount: 0.25
                }),
                ..
            }
        ));
        let args = |seat: &str| {
            ["stdin", "--ra2-dir", "retail", "--lock-view", seat]
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>()
                .into_iter()
        };
        assert_eq!(Options::parse(args("2")).unwrap().lock_view, Some(2));
        assert_eq!(Options::parse(args("8")).unwrap().lock_view, Some(8));
        assert!(Options::parse(args("0")).is_err());
        assert!(Options::parse(args("9")).is_err());
    }
}
