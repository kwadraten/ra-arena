# Vendored VERA20K 补丁

基线：`third_party/vera20k` @ `e9570f84`。只列已落地的补丁；编号与后端计划一致。文件相对于 `third_party/vera20k`。Rust 补丁点使用 `// ARENA-PATCH(n): …`，清单使用 `#`。

| 编号 | 文件：函数 / 项 | 用途 | 可上游化？ |
| --- | --- | --- | --- |
| 3 | `src/sim/replay.rs`: `ReplayEnding`, `ReplayLog::{startup_projection,ending}`, `ReplayPlayback` | 共享开局和封口结构；增长源的等帧、结束、失败和逐帧验哈希 | 可：通用 live replay cursor |
| 3 | `Cargo.toml`: `ra-arena-live-replay`；`Cargo.lock` | 使用仓库外部的共享流编解码器（manifest/lock 配套） | 否：Arena 路径和协议 |
| 3 | `src/app/frontend/launch.rs`: `ReplayLaunchRequest`, `parse_replay_args`；`src/app/handler.rs`: `accept_initialization_step` | 读取增长文件的开局，复用现有 loader | 部分：未封口的开局 |
| 3 | `src/app/match_diagnostics.rs`: `MatchDiagnostics::{install_playback,poll_live_replay,playback_status,playback_capture_ready}`；`src/app/match_runtime/sim_tick.rs`: 回放步进准入 | 接到通用播放事务，等待期间保留 UI，只在封口后结束 | 可：通用等帧提示和调度 |
| 4 | `Cargo.toml`: `arena`, `ra-arena-viewer`；`build.rs`: `main`；`src/app/{mod,initialize}.rs`: 窗口标题、图标；`src/app/frontend/launch.rs`: Arena CLI 路由 | 独立工具入口、Windows 启动栈及修改版本标识；不沿用上游图标 | 否：Arena 产品入口 |
| 4 | `src/app/handler.rs`: `window_event`；`src/app/loading/transitions.rs`: 回放安装完成分支；`src/app/match_runtime/watching.rs`: `key`, `follow_next`, `switch_view`, `whole_map` | 观察者起步，复用已有的只读镜头及视角键，屏蔽下令 | 部分：可用于一般回放 |
| 4 | `src/app/match_runtime/{sim_host,state}.rs`: `SimHost`、`MatchState::{presentation_owner,refresh_relation_colors}`；`src/app/input/commands.rs`: `preferred_local_owner` | 视角与记录的 PlayerPtr 分离，切换仅使表现缓存失效 | 可：通用独立回放视角 |
| 4 | `src/app/presentation/{frame,frame_scene,observer_strip,sidebar_render,building_anim}.rs`；`src/app/presentation/render/mod.rs`: shroud 绘制 | 由画面视角读取迷雾、侧栏、雷达、小地图和单位可见性 | 可：表现层视角 |
| 4 | `src/app/match_diagnostics.rs`: `configure_arena`, `arena_tick_hz`；`src/app/match_runtime/{frame_pacer,sim_tick}.rs`: `PacingTimer`, `local_pacing_inputs`, `advance_one_simulation_frame` | 以记录帧率播放，核对选中房屋的雷达并报告回放结束 | 可：回放节拍和状态 |
| 4 | `src/app/handler.rs`: `resumed`, `accept_initialization_step`, `window_event`, `about_to_wait`；`src/app/{initialize,mod,match_diagnostics}.rs`: 窗口初始化、`finish_capture`, `arena_capture_pending` | 复用隐藏目标作末帧诊断读回；不依赖桌面重绘与焦点，未写出 PNG/回执时不得静默成功 | 可：通用回放捕获 |
