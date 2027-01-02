//! Scripted Arena replay director. The client still owns the world and GPU.

#[path = "control_protocol.rs"]
mod protocol;
#[path = "video.rs"]
mod video;

use crate::{
    app::{
        App, AppState,
        frame::FramePass,
        frontend::launch::{AppLaunchMode, ReplayLaunchRequest, parse_replay_args},
        input::camera,
        loading::pump::{self, LoadingRequest},
        match_runtime::{sim_tick_driver as sim_tick, watching},
        presentation::{building_anim, sidebar_render},
    },
    sim::{replay::ReplayLog, scenario_session::ScenarioGameMode, world::Simulation},
    ui::game_screen::GameScreen,
};
use anyhow::{Context, Result, bail, ensure};
use protocol::{CellBlend, Command, Format, MAX_SEAT, Options, Player, Resolution};
use serde_json::{Value, json};
use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use winit::{
    dpi::PhysicalSize,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
};

pub(crate) fn run(args: impl Iterator<Item = OsString>) -> Result<()> {
    let options = Options::parse(args)?;
    let mut builder = EventLoop::builder();
    #[cfg(target_os = "macos")]
    if options.offscreen {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Prohibited);
    }
    let event_loop = builder.build()?;
    let mut app = App::default();
    app.startup_options.audio_enabled = false;
    app.arena_control = Some(Control::new(options, event_loop.create_proxy())?);
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.startup_failure.take() {
        app.arena_control
            .as_mut()
            .context("control session")?
            .reply(
                Value::Null,
                "session_failed",
                Err(anyhow::anyhow!("{error}")),
            )?;
        bail!("{error}");
    }
    Ok(())
}

enum Input {
    Line(Vec<u8>),
    Oversize,
    End,
    Failed(io::Error),
}

fn is_pipe(path: &Path) -> bool {
    #[cfg(windows)]
    return path.to_string_lossy().starts_with(r"\\.\pipe\");
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        path.metadata().is_ok_and(|meta| meta.file_type().is_fifo())
    }
    #[cfg(not(any(unix, windows)))]
    false
}

fn reader(
    mut stream: impl BufRead,
    tx: mpsc::SyncSender<Input>,
    proxy: winit::event_loop::EventLoopProxy<()>,
    turn: mpsc::Receiver<()>,
) {
    const MAX_LINE: usize = 64 * 1024;
    let mut line = Vec::new();
    while turn.recv().is_ok() {
        let input = match stream
            .by_ref()
            .take((MAX_LINE + 1) as u64)
            .read_until(b'\n', &mut line)
        {
            Ok(0) => Input::End,
            Ok(_) if line.len() <= MAX_LINE => Input::Line(std::mem::take(&mut line)),
            Ok(_) => {
                if line.last() != Some(&b'\n') {
                    if let Err(error) = stream.skip_until(b'\n') {
                        let _ = tx.send(Input::Failed(error));
                        let _ = proxy.send_event(());
                        return;
                    }
                }
                line.clear();
                Input::Oversize
            }
            Err(error) => Input::Failed(error),
        };
        let terminal = matches!(input, Input::End | Input::Failed(_));
        if tx.send(input).is_err() || proxy.send_event(()).is_err() || terminal {
            return;
        }
    }
}

struct Loaded {
    replay: Arc<ReplayLog>,
    map_beside: Option<String>,
}

impl Loaded {
    fn new(path: PathBuf, retail: &Path) -> Result<Self> {
        let ra2 = crate::util::ra2_launch::enabled();
        let AppLaunchMode::Replay(ReplayLaunchRequest {
            replay, map_beside, ..
        }) = parse_replay_args(vec![
            "--arena-replay".into(),
            path.into_os_string(),
            "--ra2-dir".into(),
            retail.as_os_str().into(),
        ])?
        else {
            bail!("not an Arena replay");
        };
        if crate::util::ra2_launch::enabled() != ra2 {
            crate::util::ra2_launch::set(ra2);
            bail!("restart the viewer with --arena-replay to change game edition");
        }
        ensure!(
            replay.standalone_startup()?.game_mode() == ScenarioGameMode::Skirmish,
            "control mode needs a completed offline skirmish replay"
        );
        Ok(Self { replay, map_beside })
    }

    fn begin(&self, state: &mut AppState, display_colors: &[(String, String)]) -> Result<()> {
        let startup = self.replay.standalone_startup()?;
        let loading = LoadingRequest::replay(startup, self.map_beside.as_deref(), display_colors)?;
        state.external_launch.clear_replay_error();
        state
            .diag
            .use_arena_presentation_clock(1000 / self.replay.header.tick_hz);
        let diag = &mut state.match_state.match_diagnostics;
        diag.begin_playback(Arc::clone(&self.replay), None, String::new());
        diag.configure_arena(true, None);
        pump::begin_loading(state, loading);
        Ok(())
    }

    fn end(&self) -> u64 {
        self.replay.ticks.last().map_or(0, |record| record.tick)
    }

    fn hash(&self, target: u64) -> Result<u64> {
        if target == self.end() {
            return self
                .replay
                .ending()
                .and_then(|end| end.state_hash())
                .context("missing replay endpoint");
        }
        if target == 0 {
            return Ok(self.replay.standalone_startup()?.initial_hash());
        }
        let i = self
            .replay
            .ticks
            .partition_point(|record| record.tick < target);
        self.replay
            .ticks
            .get(i)
            .filter(|record| record.tick == target)
            .and_then(|record| record.state_hash)
            .with_context(|| format!("no recorded state hash at frame {target}"))
    }
}

struct Pending {
    id: Value,
    frame: u64,
    started: Instant,
}

#[derive(Default, Clone, Copy)]
enum Anchor {
    #[default]
    Home,
    Cell(u16, u16),
    Blend(CellBlend),
    Unit(u64),
}

#[derive(Clone, Copy)]
struct Camera {
    anchor: Anchor,
    pan: [f32; 2],
    zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            anchor: Anchor::Home,
            pan: [0.; 2],
            zoom: 1.,
        }
    }
}

pub(crate) struct Control {
    options: Options,
    input: mpsc::Receiver<Input>,
    output: Box<dyn Write>,
    read_turn: Option<mpsc::Sender<()>>,
    reader: Option<std::thread::JoinHandle<()>>,
    reading: bool,
    initialized: bool,
    pending: Option<Pending>,
    loaded: Option<Loaded>,
    player: Option<Player>,
    camera: Camera,
    home: (f32, f32),
    seats: Vec<video::Seat>,
}

impl Control {
    fn new(options: Options, proxy: winit::event_loop::EventLoopProxy<()>) -> Result<Self> {
        let (tx, input) = mpsc::sync_channel(1);
        // A synchronous Windows duplex pipe may serialize I/O on duplicate handles.
        // Read one request per turn, so Quit can also retire the input thread
        // without waiting for the peer to close the channel.
        let (read_turn, turn) = mpsc::channel();
        let (output, reader): (Box<dyn Write>, _) = if options.channel == OsStr::new("stdin") {
            let reader = std::thread::Builder::new()
                .name("arena-control".into())
                .spawn(move || reader(io::stdin().lock(), tx, proxy, turn))?;
            (Box::new(io::stdout()), reader)
        } else {
            let path = Path::new(&options.channel);
            ensure!(
                is_pipe(path),
                "control channel must be stdin or a named pipe"
            );
            #[cfg(windows)]
            let (stream, output): (_, Box<dyn Write>) = {
                let stream = OpenOptions::new().read(true).write(true).open(path)?;
                (stream.try_clone()?, Box::new(stream))
            };
            #[cfg(not(windows))]
            let (stream, output): (_, Box<dyn Write>) = (File::open(path)?, Box::new(io::stdout()));
            let reader = std::thread::Builder::new()
                .name("arena-control".into())
                .spawn(move || reader(BufReader::new(stream), tx, proxy, turn))?;
            (output, reader)
        };
        Ok(Self {
            options,
            input,
            output,
            read_turn: Some(read_turn),
            reader: Some(reader),
            reading: false,
            initialized: false,
            pending: None,
            loaded: None,
            player: None,
            camera: Camera::default(),
            home: (0., 0.),
            seats: Vec::new(),
        })
    }

    pub(crate) fn hidden_dimensions(&self) -> Option<(u32, u32)> {
        self.options
            .offscreen
            .then_some((self.options.resolution.0, self.options.resolution.1))
    }

    pub(crate) fn retail(&self) -> &Path {
        &self.options.retail
    }

    fn reply(&mut self, id: Value, code: &str, result: Result<Value>) -> Result<()> {
        let response = match result {
            Ok(result) => json!({"id":id,"ok":true,"result":result}),
            Err(error) => {
                json!({"id":id,"ok":false,"error":{"code":code,"message":format!("{error:#}")}})
            }
        };
        serde_json::to_writer(&mut self.output, &response)?;
        self.output.write_all(b"\n")?;
        self.output.flush()?;
        Ok(())
    }

    fn resize(&mut self, state: &mut AppState, size: Resolution) -> Result<()> {
        let Resolution(w, h) = size;
        let max = state.renderer.gpu.device().limits().max_texture_dimension_2d;
        ensure!(
            w <= max && h <= max,
            "resolution exceeds GPU texture limit {max}"
        );
        self.options.resolution = size;
        let size = PhysicalSize::new(w, h);
        if self.options.offscreen {
            state.platform.capture.set_arena_capture_size(size);
        } else {
            state.platform.window.set_resizable(false);
            let _ = state.platform.window.request_inner_size(size);
        }
        let rules_source = state.frontend.chrome.rules_source();
        App::resize_surface_for_window_size(
            &state.platform, &mut state.renderer, &state.diag, &mut state.frontend,
            &mut state.match_state, rules_source, &state.shell_rules, &state.process_assets,
            &state.strings, &mut state.audio, &state.settings, size,
        );
        Ok(())
    }

    fn open(
        &mut self,
        state: &mut AppState,
        replay: PathBuf,
        resolution: Option<String>,
    ) -> Result<()> {
        let size = resolution
            .as_deref()
            .map(Resolution::parse)
            .transpose()?
            .unwrap_or(self.options.resolution);
        let replay = Loaded::new(replay, &self.options.retail)?;
        self.resize(state, size)?;
        replay.begin(state, &self.options.display_colors)?;
        self.loaded = Some(replay);
        self.player = self.options.lock_view.map(Player::Seat);
        self.camera = Camera::default();
        Ok(())
    }

    pub(crate) fn drive(
        &mut self,
        state: &mut AppState,
        event_loop: &ActiveEventLoop,
    ) -> Result<()> {
        if event_loop.exiting() {
            event_loop.set_control_flow(ControlFlow::Poll);
            return Ok(());
        }
        if !self.initialized {
            state.diag.use_arena_presentation_clock(22);
            state.platform.focus.disable_arena_focus_pause();
            state.renderer.performance_overlay.set_visible(false);
            self.resize(state, self.options.resolution)?;
            self.initialized = true;
            if let Some(path) = self.options.replay.take() {
                let started = Instant::now();
                self.open(state, path, None)?;
                self.pending = Some(Pending {
                    id: Value::Null,
                    frame: 0,
                    started,
                });
            }
        }
        if self.pending.is_some() {
            let result = (|| {
                if *state.frontend.chrome.screen() == GameScreen::Loading {
                    let rules_source = state.frontend.chrome.rules_source();
                    pump::ensure_native_loading_atlas(
                        &state.settings, &state.config, &state.renderer, &mut state.loading, &mut state.frontend,
                        &state.shell_layout, &mut state.match_state, rules_source, &state.shell_rules,
                        &mut state.process_assets, &state.strings, &mut state.audio,
                    )?;
                    pump::advance_loading(state, false)?;
                    if *state.frontend.chrome.screen() == GameScreen::Loading {
                        return Ok(false);
                    }
                }
                check_replay(state)?;
                self.home = (
                    state.match_state.input.camera_x(),
                    state.match_state.input.camera_y(),
                );
                self.seats = video::seats(
                    self.loaded.as_ref().context("no replay")?,
                    simulation(state)?,
                )?;
                if let Some(seat) = self.options.lock_view {
                    ensure!(
                        self.seats.get(seat - 1).is_some(),
                        "locked seat has no recorded start slot"
                    );
                }
                if let Some(player) = self.player.as_ref() {
                    apply_view(state, player, &self.seats)?;
                }
                Ok(true)
            })();
            if matches!(result, Ok(false)) {
                event_loop.set_control_flow(ControlFlow::WaitUntil(
                    Instant::now() + Duration::from_millis(2),
                ));
                return Ok(());
            }
            let Pending { id, frame, started } =
                self.pending.take().context("pending replay load")?;
            let result = result.and_then(|_| self.seek(state, frame, started));
            if result.is_err() {
                self.loaded = None;
            }
            self.reply(id, "replay_failed", result)?;
        }
        if let Some(turn) = self.read_turn.as_ref()
            && !self.reading
        {
            turn.send(())?;
            self.reading = true;
        }
        let request = self.input.try_recv();
        if request.is_ok() {
            self.reading = false;
        }
        match request {
            Ok(Input::Line(line)) => {
                let (id, cmd) = protocol::parse_line(&line);
                match cmd {
                    Ok(Command::Quit {}) => {
                        self.read_turn.take();
                        if let Some(reader) = self.reader.take() {
                            reader
                                .join()
                                .map_err(|_| anyhow::anyhow!("control reader panicked"))?;
                        }
                        self.reply(id, "", Ok(json!({})))?;
                        // Winit's Windows backend checks exit after AboutToWait's
                        // OS wait, so do not leave an indefinite Wait armed here.
                        event_loop.set_control_flow(ControlFlow::Poll);
                        event_loop.exit();
                        return Ok(());
                    }
                    Ok(cmd) => {
                        let result = self.dispatch(state, event_loop, id.clone(), cmd);
                        if self.pending.is_none() {
                            self.reply(id, "command_failed", result)?;
                        }
                    }
                    Err(error) => self.reply(id, "bad_request", Err(error))?,
                }
            }
            Ok(Input::Oversize) => self.reply(
                Value::Null,
                "bad_request",
                Err(anyhow::anyhow!("control line exceeds 64 KiB")),
            )?,
            Ok(Input::Failed(error)) => return Err(error).context("read control pipe"),
            Ok(Input::End) | Err(mpsc::TryRecvError::Disconnected) => {
                event_loop.set_control_flow(ControlFlow::Poll);
                event_loop.exit();
                return Ok(());
            }
            Err(mpsc::TryRecvError::Empty) => {
                event_loop.set_control_flow(ControlFlow::Wait);
                return Ok(());
            }
        }
        event_loop.set_control_flow(ControlFlow::Poll);
        Ok(())
    }

    fn dispatch(
        &mut self,
        state: &mut AppState,
        event_loop: &ActiveEventLoop,
        id: Value,
        cmd: Command,
    ) -> Result<Value> {
        let started = Instant::now();
        match cmd {
            Command::Open { replay, resolution } => {
                self.open(state, replay, resolution)?;
                self.pending = Some(Pending {
                    id,
                    frame: 0,
                    started,
                });
                return Ok(Value::Null);
            }
            Command::Status {} if self.loaded.is_none() => {
                return Ok(json!({"open":false,"offscreen":self.options.offscreen}));
            }
            _ => {}
        }
        let loaded = self.loaded.as_ref().context("no replay is open")?;
        check_replay(state)?;
        let now = simulation(state)?.session().tick();
        match cmd {
            Command::Seek { frame } => self.seek_or_reload(state, id, frame, started),
            Command::Step { frames } => self.seek_or_reload(
                state,
                id,
                now.checked_add_signed(frames)
                    .context("step outside replay")?,
                started,
            ),
            Command::View { player } => {
                ensure!(self.options.lock_view.is_none(), "view is locked");
                apply_view(state, &player, &self.seats)?;
                self.player = Some(player);
                self.status(state)
            }
            Command::Camera {
                cell,
                follow_unit,
                zoom,
                pan,
                home,
                blend,
            } => {
                self.set_camera(
                    state,
                    cell,
                    follow_unit,
                    zoom,
                    pan,
                    home == Some(true),
                    blend,
                )?;
                self.status(state)
            }
            Command::VideoMeta {} => {
                Ok(video::metadata(loaded, &self.seats, self.options.lock_view))
            }
            Command::VideoProbe {} => {
                ensure!(
                    self.options.lock_view.is_none() && state.match_state.watching_whole_map(),
                    "video_probe needs unlocked observer view"
                );
                Ok(video::probe(simulation(state)?, &self.seats))
            }
            Command::VideoProject { points, units } => {
                ensure!(
                    self.options.lock_view.is_none() && state.match_state.watching_whole_map(),
                    "video_project needs unlocked observer view"
                );
                let input = &mut state.match_state.input;
                let saved = (input.camera_x(), input.camera_y(), input.zoom_level(), input.zoom_target());
                let scroll = std::mem::take(input.pending_camera_scroll_mut());
                self.apply_camera(state);
                let projection = video::Projection::current(state);
                let input = &mut state.match_state.input;
                input.set_camera_position(saved.0, saved.1);
                input.set_zoom_level(saved.2);
                input.set_zoom_target(saved.3);
                *input.pending_camera_scroll_mut() = scroll;
                Ok(projection.project(simulation(state)?, &self.seats, &points, &units))
            }
            Command::Overlay { info, sidebar } => {
                ensure!(
                    info.is_some() || sidebar.is_some(),
                    "overlay needs info or sidebar"
                );
                if let Some(info) = info {
                    state.diag.arena_hide_info = !info;
                }
                if let Some(sidebar) = sidebar {
                    state.diag.arena_hide_sidebar = !sidebar;
                    state.renderer.arena_hide_sidebar = !sidebar;
                }
                self.status(state)
            }
            Command::Render { format, path, hash } => {
                let path = match (format, path) {
                    (_, Some(path)) => path,
                    (Format::Png, None) => PathBuf::from(format!("arena-frame-{now:06}.png")),
                    (Format::Raw, None) => bail!("raw render requires a file or binary pipe path"),
                };
                self.check_output(&path)?;
                let pixels = self.render(state, event_loop)?;
                let (w, h, bytes) = pixels.encode(format)?;
                let mut file = output_file(&path, matches!(format, Format::Raw))?;
                file.write_all(&bytes)?;
                file.flush()?;
                let mut result = json!({
                    "path":path, "frame":now, "bytes":bytes.len(), "width":w, "height":h,
                    "elapsed_ms":millis(started),
                });
                if hash.unwrap_or(true) {
                    result["sha256"] = json!(crate::util::sha256::sha256_hex(&bytes));
                    result["elapsed_ms"] = json!(millis(started));
                }
                Ok(result)
            }
            Command::Play {
                fps,
                until_frame,
                out,
            } => {
                ensure!(
                    until_frame <= loaded.end(),
                    "until_frame exceeds replay end {}",
                    loaded.end()
                );
                loaded.hash(until_frame)?;
                let samples =
                    protocol::sample_frames(now, until_frame, loaded.replay.header.tick_hz, fps)?;
                let pattern = out.contains("{index}");
                ensure!(!out.is_empty(), "play needs an output path");
                self.check_output(Path::new(&out))?;
                let mut raw = (!pattern)
                    .then(|| output_file(Path::new(&out), true))
                    .transpose()?;
                let mut count = 0u64;
                for target in samples {
                    self.advance(state, target)?;
                    let image = self.render(state, event_loop)?;
                    if let Some(raw) = raw.as_mut() {
                        raw.write_all(&image.pixels)?;
                    } else {
                        let path = out.replace("{index}", &format!("{count:06}"));
                        let (_, _, bytes) = image.encode(Format::Png)?;
                        output_file(Path::new(&path), false)?.write_all(&bytes)?;
                    }
                    count += 1;
                }
                if let Some(raw) = raw.as_mut() {
                    raw.flush()?;
                }
                let status = self.seek(state, until_frame, started)?;
                Ok(json!({
                    "frames_written":count, "fps":fps, "out":out, "end":status,
                    "elapsed_ms":millis(started),
                }))
            }
            Command::Status {} => self.status(state),
            Command::Open { .. } | Command::Quit {} => {
                unreachable!("handled before requiring a replay")
            }
        }
    }

    fn seek_or_reload(
        &mut self,
        state: &mut AppState,
        id: Value,
        frame: u64,
        started: Instant,
    ) -> Result<Value> {
        let loaded = self.loaded.as_ref().context("no replay is open")?;
        ensure!(
            frame <= loaded.end(),
            "frame exceeds replay end {}",
            loaded.end()
        );
        loaded.hash(frame)?;
        if frame < simulation(state)?.session().tick() {
            loaded.begin(state, &self.options.display_colors)?;
            self.pending = Some(Pending { id, frame, started });
            return Ok(Value::Null);
        }
        self.seek(state, frame, started)
    }

    fn advance(&self, state: &mut AppState, target: u64) -> Result<()> {
        let loaded = self.loaded.as_ref().context("no replay is open")?;
        // Include a terminal tail record if it shares the final committed tick.
        while simulation(state)?.session().tick() < target
            || (target == loaded.end()
                && state.match_state.match_diagnostics.playback_can_advance())
        {
            ensure!(
                state.match_state.match_diagnostics.playback_can_advance(),
                "replay stopped before frame {target}"
            );
            let before = simulation(state)?.session().tick();
            sim_tick::advance_arena_frame(state);
            check_replay(state)?;
            ensure!(
                simulation(state)?.session().tick() > before
                    || !state.match_state.match_diagnostics.playback_can_advance(),
                "replay made no progress at frame {before}",
            );
        }
        ensure!(
            simulation(state)?.session().tick() == target,
            "replay skipped frame {target}"
        );
        Ok(())
    }

    fn seek(&self, state: &mut AppState, target: u64, started: Instant) -> Result<Value> {
        self.advance(state, target)?;
        let expected = self
            .loaded
            .as_ref()
            .context("no replay is open")?
            .hash(target)?;
        let mut status = self.status(state)?;
        let actual = simulation(state)?.state_hash();
        ensure!(
            actual == expected,
            "frame {target} state hash mismatch: recorded {expected:016x}, actual {actual:016x}"
        );
        status["recorded_hash"] = json!(format!("{expected:016x}"));
        status["elapsed_ms"] = json!(millis(started));
        Ok(status)
    }

    fn status(&self, state: &AppState) -> Result<Value> {
        let loaded = self.loaded.as_ref().context("no replay is open")?;
        let sim = simulation(state)?;
        let view = state
            .match_state
            .sim_runtime
            .replay_view()
            .flatten()
            .map(|id| sim.interner().resolve(id))
            .unwrap_or("observer");
        Ok(json!({
            "open":true, "frame":sim.session().tick(), "last_frame":loaded.end(),
            "tick_hz":loaded.replay.header.tick_hz, "view":view, "offscreen":self.options.offscreen,
            "state_hash":format!("{:016x}",sim.state_hash()), "presentation_ms":state.radar_presentation_ms(),
            "resolution":format!("{}x{}",state.renderer.gpu.config().width,state.renderer.gpu.config().height),
            "info":!state.diag.arena_hide_info, "sidebar":state.diag.arena_sidebar(),
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn set_camera(
        &mut self,
        state: &AppState,
        cell: Option<[u16; 2]>,
        unit: Option<u64>,
        zoom: Option<f32>,
        pan: Option<[f32; 2]>,
        home: bool,
        blend: Option<CellBlend>,
    ) -> Result<()> {
        let anchors = u8::from(cell.is_some())
            + u8::from(unit.is_some())
            + u8::from(home)
            + u8::from(blend.is_some());
        ensure!(
            anchors != 0 || zoom.is_some() || pan.is_some(),
            "camera needs an operation"
        );
        ensure!(anchors <= 1, "camera anchors are mutually exclusive");
        if self.options.lock_view.is_some() {
            ensure!(
                unit.is_none(),
                "unit following is unavailable with a locked view"
            );
        }
        let mut camera = self.camera;
        let check_cell = |[x, y]: [u16; 2]| -> Result<()> {
            ensure!(
                x < 512
                    && y < 512
                    && state.match_state
                        .resolved_terrain()
                        .and_then(|map| map.cell(x, y))
                        .is_some(),
                "camera cell is outside the map"
            );
            Ok(())
        };
        if home {
            camera.anchor = Anchor::Home;
        }
        if let Some([x, y]) = cell {
            check_cell([x, y])?;
            camera.anchor = Anchor::Cell(x, y);
        }
        if let Some(blend) = blend {
            check_cell(blend.from)?;
            check_cell(blend.to)?;
            ensure!(
                (0. ..=1.).contains(&blend.amount),
                "blend amount must be in 0..=1"
            );
            camera.anchor = Anchor::Blend(blend);
        }
        if let Some(id) = unit {
            ensure!(
                unit_position(state, id).is_some(),
                "unit {id} is not in the world at this frame"
            );
            camera.anchor = Anchor::Unit(id);
        }
        if anchors != 0 {
            camera.pan = [0.; 2];
        }
        if let Some(zoom) = zoom {
            ensure!((0.5..=4.).contains(&zoom), "zoom must be in 0.5..=4.0");
            camera.zoom = zoom;
        }
        if let Some([dx, dy]) = pan {
            let [x, y] = [camera.pan[0] + dx, camera.pan[1] + dy];
            ensure!(
                x.abs() <= 65_536. && y.abs() <= 65_536.,
                "camera pan is out of range"
            );
            camera.pan = [x, y];
        }
        self.camera = camera;
        Ok(())
    }

    fn apply_camera(&self, state: &mut AppState) {
        let Resolution(w, h) = self.options.resolution;
        state.match_state.input.set_zoom_immediate(self.camera.zoom);
        camera::set_camera_position(&mut state.match_state.input, self.home);
        let (input, world) = state.match_state.camera_mut();
        camera::clamp_camera_to_playable_area(
            &state.platform, &state.renderer, input, world, &state.settings,
            w as f32, h as f32,
        );
        match self.camera.anchor {
            Anchor::Home => {
                if let Some(seat) = self.options.lock_view.and_then(|i| self.seats.get(i - 1)) {
                    let [x, y] = seat.start;
                    let (input, world) = state.match_state.camera_mut();
                    camera::center_camera_on_cell(
                &state.platform, &state.renderer, state.frontend.chrome.screen(), input, world, &state.settings, x, y,
            );
                }
            }
            Anchor::Cell(x, y) => {
                let (input, world) = state.match_state.camera_mut();
                camera::center_camera_on_cell(
                &state.platform, &state.renderer, state.frontend.chrome.screen(), input, world, &state.settings, x, y,
            );
            },
            Anchor::Blend(blend) => {
                let point = |[x, y]: [u16; 2]| {
                    let z = state.match_state
                        .resolved_terrain()
                        .and_then(|t| t.cell(x, y))
                        .map_or(0, |c| c.level);
                    camera::cell_centre_world_point(x, y, z)
                };
                let (x0, y0) = point(blend.from);
                let (x1, y1) = point(blend.to);
                let (w, h) = camera::tactical_centring_size(
                    &state.platform, &state.renderer, state.frontend.chrome.screen(),
                    state.match_state.match_presentation.sidebar_layout_spec(), &state.settings,
                );
                let target = camera::tactical_camera_top_left(
                    (x0 + (x1 - x0) * blend.amount, y0 + (y1 - y0) * blend.amount),
                    w as f32,
                    h as f32,
                    state.match_state.input.zoom_level(),
                );
                camera::set_camera_position(&mut state.match_state.input, target);
            }
            Anchor::Unit(id) => {
                if let Some((x, y, z)) = unit_position(state, id) {
                    let (input, world) = state.match_state.camera_mut();
                    camera::center_camera_on_lepton_point(
                        &state.platform, &state.renderer, state.frontend.chrome.screen(),
                        input, world, &state.settings, x, y, z,
                    );
                }
            }
        }
        let input = &mut state.match_state.input;
        let pan = (
            input.camera_x() + self.camera.pan[0],
            input.camera_y() + self.camera.pan[1],
        );
        camera::set_camera_position(input, pan);
        let (input, world) = state.match_state.camera_mut();
        camera::clamp_camera_to_playable_area(
            &state.platform, &state.renderer, input, world, &state.settings,
            w as f32, h as f32,
        );
    }

    fn render(&self, state: &mut AppState, event_loop: &ActiveEventLoop) -> Result<Image> {
        let Resolution(w, h) = self.options.resolution;
        // Stock RA2/VERA can reveal the map on defeat. A locked export has no
        // spectator phase: once the seat is defeated, emit black instead.
        if let Some(i) = self.options.lock_view {
            let owner = self
                .seats
                .get(i - 1)
                .context("locked seat is not available")?
                .owner;
            let sim = simulation(state)?;
            if sim.houses().get(&owner).is_none_or(|h| h.is_defeated()) {
                return Ok(Image {
                    w,
                    h,
                    pixels: vec![0; w as usize * h as usize * 4],
                });
            }
            ensure!(
                state.match_state.sim_runtime.replay_view() == Some(Some(owner))
                    && !state.match_state.control.sandbox_full_visibility(),
                "locked seat lost its presentation view"
            );
        }
        self.apply_camera(state);
        let ms = state.radar_presentation_ms();
        let rules_source = state.frontend.chrome.rules_source();
        sidebar_render::advance_sidebar_credits(&mut state.match_state.presentation_mut(),
            rules_source, &state.shell_rules, 1, ms);
        building_anim::update_power_bar_anim(
            &state.platform, &state.renderer, state.frontend.chrome.screen(), &mut state.match_state.presentation_mut(),
            &state.settings, ms, 1,
        );
        sidebar_render::refresh_sidebar_projection(
            &state.platform, &state.renderer, &state.diag,
            state.frontend.presentation_view(state.match_state.session_mode()),
            &mut state.match_state.presentation_mut(), rules_source, &state.shell_rules,
            &state.process_assets, &state.strings, &mut state.audio, &state.settings,
        );
        state.diag.arena_readback = Some(None);
        let outcome = App::render_frame(state, event_loop, None, None, FramePass::Draw);
        let pixels = state.diag.arena_readback.take().flatten();
        outcome?;
        Ok(Image {
            w,
            h,
            pixels: pixels.context("GPU did not produce a frame")?,
        })
    }

    fn check_output(&self, path: &Path) -> Result<()> {
        ensure!(
            path.as_os_str() != self.options.channel,
            "output cannot be the control channel"
        );
        Ok(())
    }
}

fn simulation(state: &AppState) -> Result<&Simulation> {
    state
        .match_state
        .sim_runtime
        .runtime()
        .map(|rt| &rt.simulation)
        .context("no installed simulation")
}

fn check_replay(state: &AppState) -> Result<()> {
    if let Some(error) = state.external_launch.error() {
        bail!("{error}");
    }
    if let GameScreen::MissionResult { detail, .. } = state.frontend.chrome.screen() {
        bail!("{detail}");
    }
    ensure!(
        *state.frontend.chrome.screen() == GameScreen::InGame,
        "replay did not reach the match"
    );
    Ok(())
}

fn apply_view(state: &mut AppState, player: &Player, seats: &[video::Seat]) -> Result<()> {
    use crate::sim::house_state::HouseUiName;
    use watching::WatchView as View;
    let sim = simulation(state)?;
    let before = sim.state_hash();
    let owner = |seat: usize| -> Option<_> {
        if seats.is_empty() {
            ra_arena_live_replay::view::players(sim).nth(seat - 1)
        } else {
            seats.get(seat - 1).map(|seat| seat.owner)
        }
    };
    let next = match player {
        Player::Seat(seat @ 1..=MAX_SEAT) => {
            View::Player(owner(*seat).context("seat not in replay")?)
        }
        Player::Seat(_) => bail!("seat must be 1..{MAX_SEAT}"),
        Player::Name(name) if name.eq_ignore_ascii_case("observer") => View::Observer,
        Player::Name(name) => View::Player((1..=MAX_SEAT).filter_map(owner).find(|&owner| {
            sim.interner().resolve(owner).eq_ignore_ascii_case(name)
                || sim.houses().get(&owner).is_some_and(|house| {
                    matches!(house.ui_name(), HouseUiName::Handle(handle) if handle.eq_ignore_ascii_case(name))
                })
        }).with_context(|| format!("unknown player {name:?}"))?),
    };
    crate::app::input_driver::set_arena_view(
        &state.platform, &mut state.match_state, &mut state.audio.sfx_player,
        match next { View::Player(owner) => Some(owner), _ => None },
    );
    ensure!(
        simulation(state)?.state_hash() == before,
        "presentation view changed the simulation hash"
    );
    Ok(())
}

fn unit_position(state: &AppState, id: u64) -> Option<(i32, i32, i32)> {
    let sim = simulation(state).ok()?;
    let entities = sim.entities();
    let entity = entities.get(id)?;
    entities
        .is_object_alive(id)
        .then(|| camera::entity_lepton_coord(sim, entity, entities.status(id).is_some_and(|s| s.on_bridge())))
}

fn millis(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.
}

fn output_file(path: &Path, raw: bool) -> Result<File> {
    let pipe = is_pipe(path);
    ensure!(raw || !pipe, "PNG output must be a regular file");
    OpenOptions::new()
        .write(true)
        .create_new(!pipe)
        .open(path)
        .with_context(|| format!("open output {}", path.display()))
}

struct Image {
    w: u32,
    h: u32,
    pixels: Vec<u8>,
}

impl Image {
    fn encode(self, format: Format) -> Result<(u32, u32, Vec<u8>)> {
        use image::ImageEncoder;
        let Self { w, h, mut pixels } = self;
        ensure!(
            pixels.len() as u64 == u64::from(w) * u64::from(h) * 4,
            "unexpected readback dimensions"
        );
        if matches!(format, Format::Raw) {
            return Ok((w, h, pixels));
        }
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png).write_image(
            &pixels,
            w,
            h,
            image::ExtendedColorType::Rgba8,
        )?;
        Ok((w, h, png))
    }
}
