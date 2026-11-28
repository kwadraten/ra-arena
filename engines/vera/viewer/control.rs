//! Scripted Arena replay director. The client still owns the world and GPU.

#[path = "control_protocol.rs"]
mod protocol;

use crate::{
    app::{
        App, AppState,
        frame::FramePass,
        frontend::launch::{AppLaunchMode, ReplayLaunchRequest, parse_replay_args},
        input::camera,
        loading::pump::{self, LoadingRequest},
        match_runtime::{sim_tick, watching},
        presentation::{building_anim, sidebar_render},
    },
    sim::{replay::ReplayLog, scenario_session::ScenarioGameMode, world::Simulation},
    ui::game_screen::GameScreen,
};
use anyhow::{Context, Result, bail, ensure};
use protocol::{Command, Format, Options, Player, Resolution};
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
        ensure!(
            replay.standalone_startup()?.game_mode() == ScenarioGameMode::Skirmish,
            "control mode needs a completed offline skirmish replay"
        );
        Ok(Self { replay, map_beside })
    }

    fn begin(&self, state: &mut AppState) -> Result<()> {
        let startup = self.replay.standalone_startup()?;
        let loading = LoadingRequest::replay(startup, self.map_beside.as_deref())?;
        state.frontend.external_launch_error = None;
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
                .context("missing replay endpoint")
                .map(|end| end.state_hash());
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
        let max = state.renderer.gpu.device.limits().max_texture_dimension_2d;
        ensure!(
            w <= max && h <= max,
            "resolution exceeds GPU texture limit {max}"
        );
        self.options.resolution = size;
        let size = PhysicalSize::new(w, h);
        if self.options.offscreen {
            state.platform.capture_client_size = Some(size);
        } else {
            state.platform.window.set_resizable(false);
            let _ = state.platform.window.request_inner_size(size);
        }
        App::resize_surface_for_window_size(state, size);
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
        replay.begin(state)?;
        self.loaded = Some(replay);
        self.player = None;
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
            state.platform.pause_on_focus_loss = false;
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
                if state.frontend.screen == GameScreen::Loading {
                    pump::ensure_native_loading_atlas(state)?;
                    pump::advance_loading(state, false)?;
                    if state.frontend.screen == GameScreen::Loading {
                        return Ok(false);
                    }
                }
                check_replay(state)?;
                self.home = (
                    state.match_state.input.camera_x,
                    state.match_state.input.camera_y,
                );
                if let Some(player) = self.player.as_ref() {
                    apply_view(state, player)?;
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
                apply_view(state, &player)?;
                self.player = Some(player);
                self.status(state)
            }
            Command::Camera {
                cell,
                follow_unit,
                zoom,
                pan,
            } => {
                self.set_camera(state, cell, follow_unit, zoom, pan)?;
                self.status(state)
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
                }
                self.status(state)
            }
            Command::Render { format, path } => {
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
                Ok(json!({
                    "path":path, "frame":now, "bytes":bytes.len(), "width":w, "height":h,
                    "sha256":crate::util::sha256::sha256_hex(&bytes),
                    "elapsed_ms":millis(started),
                }))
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
            loaded.begin(state)?;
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
            "resolution":format!("{}x{}",state.renderer.gpu.config.width,state.renderer.gpu.config.height),
            "info":!state.diag.arena_hide_info, "sidebar":state.diag.arena_sidebar(),
        }))
    }

    fn set_camera(
        &mut self,
        state: &AppState,
        cell: Option<[u16; 2]>,
        unit: Option<u64>,
        zoom: Option<f32>,
        pan: Option<[f32; 2]>,
    ) -> Result<()> {
        ensure!(
            cell.is_some() || unit.is_some() || zoom.is_some() || pan.is_some(),
            "camera needs an operation"
        );
        ensure!(
            cell.is_none() || unit.is_none(),
            "cell and follow_unit are mutually exclusive"
        );
        let mut camera = self.camera;
        if let Some([x, y]) = cell {
            ensure!(
                x < 512
                    && y < 512
                    && state
                        .resolved_terrain()
                        .and_then(|map| map.cell(x, y))
                        .is_some(),
                "camera cell is outside the map"
            );
            camera.anchor = Anchor::Cell(x, y);
            camera.pan = [0.; 2];
        }
        if let Some(id) = unit {
            ensure!(
                unit_position(state, id).is_some(),
                "unit {id} is not in the world at this frame"
            );
            camera.anchor = Anchor::Unit(id);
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

    fn render(&self, state: &mut AppState, event_loop: &ActiveEventLoop) -> Result<Image> {
        let Resolution(w, h) = self.options.resolution;
        state.match_state.input.zoom_level = self.camera.zoom;
        state.match_state.input.zoom_target = self.camera.zoom;
        camera::set_camera_position(&mut state.match_state.input, self.home);
        camera::clamp_camera_to_playable_area(state, w as f32, h as f32);
        match self.camera.anchor {
            Anchor::Home => {}
            Anchor::Cell(x, y) => camera::center_camera_on_cell(state, x, y),
            Anchor::Unit(id) => {
                if let Some((x, y, z)) = unit_position(state, id) {
                    camera::center_camera_on_lepton_point(state, x, y, z);
                }
            }
        }
        let input = &mut state.match_state.input;
        let pan = (
            input.camera_x + self.camera.pan[0],
            input.camera_y + self.camera.pan[1],
        );
        camera::set_camera_position(input, pan);
        camera::clamp_camera_to_playable_area(state, w as f32, h as f32);
        sidebar_render::advance_sidebar_credits(state, 1);
        let ms = state.radar_presentation_ms();
        building_anim::update_power_bar_anim(state, ms, 1);
        sidebar_render::refresh_sidebar_projection(state);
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
    if let Some(error) = state.frontend.external_launch_error.as_ref() {
        bail!("{error}");
    }
    if let GameScreen::MissionResult { detail, .. } = &state.frontend.screen {
        bail!("{detail}");
    }
    ensure!(
        state.frontend.screen == GameScreen::InGame,
        "replay did not reach the match"
    );
    Ok(())
}

fn apply_view(state: &mut AppState, player: &Player) -> Result<()> {
    use crate::sim::house_state::HouseUiName;
    use watching::View;
    let sim = simulation(state)?;
    let before = sim.state_hash();
    let mut players = ra_arena_live_replay::view::players(sim);
    let next = match player {
        Player::Seat(seat @ 1..=2) => View::Player(players.nth(seat - 1).context("seat not in replay")?),
        Player::Seat(_) => bail!("seat must be 1 or 2"),
        Player::Name(name) if name.eq_ignore_ascii_case("observer") => View::Observer,
        Player::Name(name) => View::Player(players.find(|&owner| {
            sim.interner().resolve(owner).eq_ignore_ascii_case(name)
                || sim.houses().get(&owner).is_some_and(|house| {
                    matches!(house.ui_name(), HouseUiName::Handle(handle) if handle.eq_ignore_ascii_case(name))
                })
        }).with_context(|| format!("unknown player {name:?}"))?),
    };
    drop(players);
    watching::switch_view(state, next);
    ensure!(
        simulation(state)?.state_hash() == before,
        "presentation view changed the simulation hash"
    );
    Ok(())
}

fn unit_position(state: &AppState, id: u64) -> Option<(i32, i32, i32)> {
    let sim = simulation(state).ok()?;
    let entity = sim.entities().get(id)?;
    entity
        .lifecycle
        .object_alive()
        .then(|| camera::entity_lepton_coord(sim, entity))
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
