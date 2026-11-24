# VERA20K P0 可行性验证

基线：vendored `e9570f84`。以下 `src/…:行号` 均相对于 `third_party/vera20k/`。`VERIFIED` 表示实测通过或已找到明确源码路径；`PARTIAL` 表示仍有边界或缺少实测；`BLOCKED` 表示所需路径未跑通。

## 1. 构建与性能 — PARTIAL

Windows MSVC，`rustc`/`cargo` 1.95.0；上游 `rust-toolchain.toml:2` 跟踪 `stable`，两个 `Cargo.toml:4`（根、`src/`）均为 edition 2024，没有声明 MSRV。使用 `CARGO_TARGET_DIR` 指向仓库根的 `target`；仅由环境传入 `RA2_DIR`。

| 命令（上游根目录） | Rust 1.95.0 | 改用 `cargo +1.98.0` |
|---|---|---|
| `cargo build --release -p vera20k-core --bin sim-bench` | 111.29 秒，退出 101 | 278.82 秒，成功 |
| `cargo build --profile fast -p vera20k --bin vera20k` | 210.02 秒，退出 101 | 537.04 秒，成功 |

1.95 的两处失败均为 `E0658`：`usize::isolate_lowest_one()`（`src/sim/world/substrate.rs:140–158`）。这不是 edition 或零售资产问题。若工具链必须锁 1.95，两个正索引处可换等价 `index & index.wrapping_neg()`，本阶段未打补丁。

1.98 构建的 `sim-bench --scenario skirmish --map XMP02T2.MAP --houses 2 --ticks 300` 使用零售地图，1 人对 1 电脑，66 ms 模拟步长，活跃对象 60→61。平均 **0.25 ms/tick**，p50 0.19、p95 0.62、max 2.89 ms；载图约 1 秒（不计入步进均值），末态 `fa9d0b6e4c34cffa`。计时输出定义见 `src/bin/sim-bench.rs:825–840`。这是开局小场景结果，不是满负载预算。

## 2. 双人席无头开局 — VERIFIED

复现：仓库根设置 `RA2_DIR` 和 `CARGO_TARGET_DIR` 后运行 `cargo +1.98.0 run --release --locked --manifest-path engines/vera/spike/Cargo.toml -- XMP02T2.MAP 45`。`XMP02T2.MAP` 实际来自零售 `multimd.mix`；种子 `0xc0ffee`，Battle，`bases=true`、`unit_count=0`、无 AI 席。两席分别指定颜色 0/1、起点 0/1。300 帧无输入期间两辆 MCV 的 ID、数量、坐标不变；随后用各自 owner 发 `DeployMcv`，两条命令均被接纳（`execute_tick=301`），第 421 帧两席均已得到建造场。

| House | `is_human` / `player_control` | 第 0 / 300 帧 | 第 421 帧 |
|---|---|---|---|
| `Player` / Americans | `true / true` | 1：`AMCV` @ (135,80) | 1：`GACNST` @ (134,79) |
| `Second` / Russians | `true / false` | 1：`SMCV` @ (71,118) | 1：`NACNST` @ (70,117) |
| `Neutral` / `Special` | 均 `false / false`，均被动 | 分别 30 / 0 | 分别 30 / 0 |

`headless_scenario::load_session` 不经过菜单，直接接收已解析的席位（`src/headless_scenario.rs:167–196`）。`MatchLaunchDescriptor::from_resolved` 检查随机国家/颜色是否已解析而不要求一席；`normalized_launch_slots` 从人类列表建 `is_human=true` 的各 House，不同起点可各自成 House（`src/sim/scenario_bootstrap/launch_houses.rs:149–185,764–824`）；起始 MCV 走同文件 `:546–650`。`player_control` 仍只标本地席（`:315–331`），不是另一席被 AI 代打的证据；Skirmish 的 `is_controlled_by_human` 用 `is_human`，AI 基建和组队入口排除该席（`src/sim/house_state.rs:2811`、`src/sim/ai_base_building.rs:412`、`src/sim/ai_team_creation.rs:136–147`）。常规单位 Guard/自动还击不等于接管。

离线 UI 仍以一名本地人为入口；`src/app/match_bootstrap.rs:824–857` 的已验证开局分类不接受多人，不能当成 core 席位限制。总席位常量（含人/电脑，不含固定被动 House）120，回放也检查该上限；地图可用起点、共享起点合并规则另约束实际席位数（`src/skirmish_launch.rs:28–45`、`src/sim/replay/blueprint.rs:216–222`、`src/sim/scenario_bootstrap/prefix_plan.rs:569–609`）。P0 不认证多于两席。

## 3. 回放和步长 — VERIFIED

spike 以 22 ms 和 66 ms 各跑一次：`ReplayRunner::verify` 均核对通过 **421/421** 个帧哈希，末态均 `62ace772399e88b7`。额外将 22 ms 记录写盘、重新 `ReplayLog::load` 校验，并用客户端 `--replay-verify` 校验（退出 0，同 421 帧和末态）。这证明该测试在各自步长下可重放，不代表其它场景的两种步长等价。

`ReplayLog` v6。帧 0 的 `ReplayStartup::capture` 要求已开始、路径/目标扫描 batching 与效果动画；校验端还启用 idle sleep，host 应匹配四项（`src/sim/replay.rs:753–786,874–895,1480–1541`）。每帧记录 `take_admitted_commands()` 与该帧 `state_hash`，最后 `finish` 保存独立末态；不要记录未经引擎接纳的 bot 请求（客户端实例见 `src/app/match_runtime/sim_tick.rs:1843–1861`）。

**P1 修正：** 不可把「每帧」解释成只记录 `frame_committed`。真实胜负可在未递增帧号的尾步产生哈希和终局分数；此时须按客户端一样记录这条尾步（日志末两条可同帧号），否则逐帧哈希都能通过但末态校验会失败。

客户端普通 Skirmish 步进 **22 ms**（45 Hz，`src/app/types.rs:26–28`、`src/app/match_runtime/sim_tick.rs:1911`）；headless 工具默认 **66 ms**（15 Hz，`src/headless_scenario.rs:147–151`）。`ReplayPlayback` 用记录的 `startup.tick_ms` 驱动 sim，而不是写死 22；头部必须满足整数 `1000 / tick_hz == tick_ms`（`src/sim/replay.rs:950–963,1256–1257,1394–1403`）。不要把回放的模拟步长、客户端墙钟播放速度和原版 INI 的逻辑帧换算混为一谈。

## 4. 光标动作 — VERIFIED（完整查询不在 core）

**P1 修正：** `cell_move_action` 虽可从无头 core 调用，但离线 Skirmish 中它把发令权限定为本地 `PlayerPtr`。即使传入第二席的 `viewer`，第二席单位仍一律得到 `None`；不能原样拿它做双席移动裁决。P1 对非本地席改用公开的迷雾和移动区/地形基础检查，不切换引擎的本地房屋。完整双席光标裁决仍由补丁 #8 解决。

等价入口是客户端 `ActionQuery::selection_action` → `best_object_action`，空格走 `empty_cell` / `what_action_on_cell`，物体走 `capability_cursor_for_hover`，相关鼠标发令在 `context_order::queue::try_queue_context_order`（`src/app/input/cursor.rs:401–421,521,557,711,919,970,1822`；`src/app/input/context_order/queue.rs:234–252`）。它结合选中对象优先级、房屋关系、迷雾、修饰键和对象/格子反馈；这些入口不是外部 crate 可调用 API。core 可无 GPU 调用 `Simulation::cell_move_action`、`foot_cell_shroud_action`、`entry_click_action`、`unit_repair_action`、`engineer_building_action`、`infiltrator_building_action`（`src/sim/world/move_cell_input.rs:127,716`、`src/sim/world/world_orders.rs:575,1032,1655,1784`）。#8 下沉可测试的动作裁决，不搬屏幕拾取、鼠标状态、光标图形；不把 `Command` 能入队当成光标允许。

## 5. 敌方联系人 — PARTIAL（core 有构件，无统一查询）

- 普通绘制并非按对象 `discovered` 过滤：`tactical_entity_admission` 先过滤生命周期/运输/地道、不可见建筑及迷雾冻结建筑，再用 `DrawState::for_entity`；零售风格 shroud 由 A buffer 遮像素。半透明雾才从绘制/拾取计划剔除未见敌人：视战局设置取 `is_cell_revealed` 或 `is_cell_visible`，并排除敌方 gap。见 `src/app/presentation/instances/helpers.rs:237–287,580–681`、`src/render/shroud_buffer.rs:153`。
- `observer_draw_context` 取传感器与伪装侦测；`Seen` 调用 core 的 `GameEntity::visual_character`，`DrawState::entity_decision` 决定隐藏、半透明及伪装（`src/app/presentation/instances/helpers.rs:102–169`、`src/app/presentation/frame.rs:572–604`、`src/sim/game_entity.rs:1554–1594`、`src/render/draw_state.rs:319–375`）。`draw_objects_cloaked`/`cloaked_by_houses` 是格子 cloak/generator 数据，不等于某物体可见。core 有私有 `techno_discovered_by_viewer`：lockstep 用人类位图，离线只有 current/other 历史位；它不是即时可见性，也不是离线任意席的独立发现标志（`src/sim/world/lifecycle/discovery.rs:151–167`）。
- **Arena 建议（有意比零售绘制保守）**：仅输出活着、在场、未进运输/地道/地下、规则不隐藏且真实关系为 Enemy 的对象；以锚格要求 `is_cell_visible && !is_cell_gap_covered`，过滤 `is_object_fogged` 冻结记录；完全隐形须 `senses_object_for_house`，建筑/过渡视觉用同一 `visual_character` 排除隐藏。伪装须正向侦测：有活动伪装而 `detects_disguise_for_house` 为假，就不发真实敌方 ID 或类型；单靠 `is_disguised_to` 不够，它可因伪装成第三方而返回假，但仍可能画成假类型。View 和动作执行时重查用同一个谓词，不用已探索或全图观察者结果代替。依据 `src/sim/vision/mod.rs:1555,1860,1935,2026–2045`、`src/sim/cloak_disguise.rs:611–636,676–709,868–878`。尚需每席视野、Spy/Mirage、gap、建筑边缘（锚格保守性）用例。
- 实测第 300 帧，两席分别在自己的 MCV 格得到 `visible/revealed=true/true`，对手格均 `false/false`。离线 `read_fog_viewers` 含全部人类并供普通对象视野更新使用；某些初始化/全图路径只遍历 `represented_player_maps`，离线仅 current House。不能从 `is_human` 推出所有迷雾事件必然对称（`src/sim/world/shroud_refresh.rs:249–278,1618–1635,1989–1999,2926–2960`）。

## 6. 生产与命令 — PARTIAL（映射已定位，手动恢复标志未公开）

- `SuspendProduction { category }` 只暂停该房屋的类别队列头，不接受类型；host 要按原 SDK 的类型先匹配当前头，不匹配就拒绝，不能暂停别的型号。`QueueProduction { type_id }` 可开始/排队/续造；取消为 `CancelProductionByType { type_id, all }`（`src/sim/command.rs:1615–1635`、`src/sim/production/factory_lifecycle.rs:279–295`）。
- 手动暂停令 `suspended=true` 且清速率，缺钱回滚当前步并置 `on_hold=true` 而保留运行速率；两标志可并存，完成也 `suspended`。`queue_view_for_owner` 公开 `type_id, display_name, queue_category, state`；队尾 `Queued`，头的 cameo 状态 `Building/Paused/Done` **不会把缺钱单列**；其 `progress` 仅 test-support。生产版用 `sim.production().factories().view(owner, category)` 读头的 `progress/on_hold/suspended` + `complete_object()`；区分完成、停止、缺钱，不把一切 `suspended` 都叫用户暂停（内部 `auto_resume_blocked` 非公开）。进度 `0..=54`，可用 `min(progress,54)*100/54`（先扩位），队尾 0。见 `src/sim/production/production_queue.rs:1275–1327`、`production_types.rs:27–38`（同目录）、`factory.rs:40,355–425,873–929,1055`（同目录）、`factory/state.rs:30`（同目录）。
- 兼容桥只列出/接受手动暂停后的 `resume`（`native/arena_production.h:542–544,788–791`）。core 内部区分系统暂停（`automatic_resume_pending`，`src/sim/production/factory.rs:1387–1397`），只凭 `FactoryView::suspended` 无法精确移植该闸门；应公开只读暂停原因，不开放内部状态写入。
- **无头出兵**：零售式自动交付由**本地** sidebar strip 生成，不能指望 `FrameEffects::empty()` 代两席发出 `PLACE`（`src/sim/production/production_queue.rs:115–172`）。host 应对每席完成的移动类别提交 `PlaceProducedMobile { category }` 并记入回放，验证出厂与统计；普通建筑仍显式 `PlaceReadyBuilding { type_id, rx, ry }`（`src/sim/world/world_commands.rs:877–901`、`src/sim/production/production_placement.rs:251–350`）。后者在 core 按请求类型选类别、用类别头的真实类型落地，故 host 要另核对类型是否匹配。

| Arena 动作 | `Command`（普通模式） | 源码证据 |
|---|---|---|
| 强攻对象 | `Attack { attacker_id, target_id }`，无 force 位 | `src/sim/command.rs:1581–1583`；客户端 Ctrl 只影响输入裁决，普通 Attack 和 Ctrl Attack 同一 payload（`src/app/input/context_order/click_command.rs:402–440`）。格子才用 `ForceAttackCell { attacker_id, target_rx, target_ry }`。 |
| Spy 伪装 | `Attack { attacker_id: spy, target_id: infantry }` | 武器弹头 `MakesDisguise` 命中才走 `disguise_as`，不是 `MegaMission::Enter` 或独立伪装变体（`src/sim/combat/world_receiver.rs:3359–3369`、`src/sim/cloak_disguise.rs:1069`）。 |
| IFV 修自己车辆 | `Attack { attacker_id: ifv, target_id: vehicle }` | Repair29 转 Attack1，IFV 必须已装工程师并通过维修能力/目标检查（`src/app/input/context_order/orders.rs:29–39,112–124`；`src/sim/world/world_orders.rs:575–593`）。 |
| 部署步兵 / MCV / 卸载 | `ToggleInfantryDeploy { entity_id }` / `DeployMcv { entity_id }` / `UnloadPassengers { transport_id }` | 步兵为 `DeployFire` 切换；`DeployMcv` 也用于车辆 SimpleDeployer；卸载走该类的 Unload（`src/sim/command.rs:1602–1607,1646–1647,1675–1683`）。 |
| 工程师占领/修建筑，Spy 渗透 | `CaptureBuilding { engineer_id: actor, target_building_id }` | 同一 Capture 走抵达时的类分派；Spy 也使用历史字段 `engineer_id`。桥维修小屋另有 Enter 分支，不能当成普通建筑维修（`src/sim/command.rs:1648–1655`、`src/sim/world/world_orders.rs:2170–2217,2427–2441,2485–2533`）。 |
| 搭乘 | `MegaMission { entity_id: actor, mission: Enter, target: None, destination: Some(TargetKind::Entity(transport)) }`；可用 `Command::clicked_mission` 构造 | `src/app/input/context_order/entry.rs:334–357`，`src/sim/command.rs:1720–1725,1933–1947`。 |

## 7. 可玩区域 — VERIFIED（源码）

用 `sim.playfield_bounds()` 和 `sim.resolved_terrain()` 传给 `sim::cell_rect::cell_is_in_playfield_height_aware`（`src/sim/world/sim_state_access.rs:347`、`src/sim/cell_rect.rs:1063–1083`）；底层 `PlayfieldBounds::contains_height_aware_packed` 对应 `MapClass::IsCellInPlayfield`，用有符号高度、坡度和归一化 `LocalSize`，不是网格矩形查询（`src/map/playfield.rs:30–75,101–156`）。先校验协议坐标范围，避免 packed 坐标别名。MCV 原地部署以当前位置加 `(-1,-1)` 为基址，`try_to_deploy` 暂移除 MCV 再验真实地基，不可时可向备选点移动（`src/sim/mcv_deploy.rs:218–283`、`src/sim/build_site.rs:102,184`）。Arena 对有 `DeploysInto` 的车辆目的格做额外 3×3 边缘缓冲（`native/arena_native.cpp:184–196`）：对 9 格分别调用边界查询，不替代占用/地基合法性。

## 8. 生效时防滥用 — VERIFIED（补丁点，未修改）

- **#1 渗透**：`src/sim/world/world_orders.rs:2485–2513` 的 `infantry_per_cell_infiltrator_entry`，在 `consumed` 的 Spy 分支选择前用**当前**双方 House、actor `!engineer && agent && infiltrate`、building `spyable` 复查 Enemy，失败进 `turn_away_from_building`（`:2532`；原桥 `native/arena_special.h:86–100`、`native/arena_policy.h:11–15,35–42`）。只在 `infiltrate_building` 内 return 仍会吞掉 Spy；其接口只收到 infiltrator House，并在零售仅拒同屋/Ares 才拒盟友（`src/sim/spy_infiltration.rs:178–213`）。公共入口在此之前触发 Building Entered1，可能改变权属；门禁须在事件后。
- **#2 时空**：原桥挂的是 `TemporalClass::Fire/InitiateWarp`（`native/arena_special.h:103–112`），对应 `src/sim/temporal.rs:427–442`。最小等价补丁在函数入口、清理俘虏/旧链接前，对解算后的受体检查当前 `Enemy || Neutral`（排除 Own/Ally/Unknown）。实际弹头链为 `src/sim/combat/world_receiver.rs:3328–3336` → `src/sim/temporal.rs:323–392`，若需连 bunker 重定向的改目标也拒绝，则在 `:362–381` 改目标前拦截。若计划还要求**连弹体也不发**，才在 `src/sim/combat/world_fire.rs:1483–1535` 的 `emit_admitted_fire` 追加 gate：解析实际 `selected.weapon`、检查目标后，发弹/附加效果前用 `rules.weapon_warhead(weapon).temporal`。不能用发弹时检查替代命中时检查；回归覆盖下令后及发射后换主、盟友及中立。

## 9. Viewer — PARTIAL（已找到基础设施；未运行 GPU 观战/捕获）

- **隐藏窗口与读帧**：`--map-picture` 是独立于 tactical `map_observation` 的隐藏 GPU 渲染（`src/app/map_picture.rs:1–20,35–49`、`src/app/map_picture/session.rs:267–289`）。`HiddenRun` 从 handler 提供 capture 尺寸，`startup_window_projection` 设初始不可见（`src/app/handler.rs:1203–1223`、`src/app/initialize.rs:136–143,501`）；`src/app/frame.rs:1540–1565,1850` 读 swapchain，`src/render/frame_readback.rs:52,119,156–171` 做纹理复制与缓冲映射。`--replay-capture` 也可输出最终 PNG，但 replay request 本身未接入这个隐藏窗口选择；当前不是无 surface 渲染，也不是任意帧 API。
- **时钟**：世界表现有 sim `binary_frame`（`src/app/presentation/frame.rs:1263–1274`），不是所有像素都只由 sim 帧决定：`radar_presentation_ms` 默认为墙钟；诊断有 `MapExactStep`，用 committed tick × 固定 22 ms；speech/渲染另有墙钟（`src/app/diagnostics/state.rs:263–303`、`src/app/frame.rs:1378–1382`、`src/app/presentation/render/build_instances.rs:516,881`）。复用/扩展时钟注入并固定合成、相机、HUD、随机源和资源完成顺序；PNG 字节可复现仍须在固定 GPU/backend 和配置实测。
- **回放和视角**：CLI `--replay … --ra2-dir … [--replay-capture …]` → handler `begin_playback` → `ReplayPlayback::prepare`，客户端已拦截游戏输入（`src/app/frontend/launch.rs:340–387`、`src/app/handler.rs:1045,1408–1467`、`src/app/match_diagnostics.rs:302–344`）；未见普通菜单回放入口。`watching::key/follow_next/switch_view/next_view` 轮换未败人类及全图观察者，并刷新 sidebar、shroud、minimap；目前 `active` 要求 live network，handler 又显式排除 replay（`src/app/match_runtime/watching.rs:15–29,54–68,130–220`）。让 viewer 视角独立于裁判/回放状态：`Simulation::follow_house` 改当前 House、发现标记和 `player_control`，后者在线不入 hash，离线却入 hash（`src/sim/world/lifecycle/discovery.rs:75–108`、`src/sim/world/world_hash.rs:830–845`）。
- **增长回放接入点**：`MatchDiagnostics` 持有 `ReplayPlayback`，`SimHost` 持有 `SimRuntime` 和展示快照（`src/app/match_diagnostics.rs:37–48,374–388`、`src/app/match_runtime/sim_host.rs:71,130,353,466,497`）。在 `advance_one_simulation_frame` 的 `playback.advance` 分支接帧（`src/app/match_runtime/sim_tick.rs:1968,2332–2367`），复用同一帧结果/校验。当前 core 是 `Arc<ReplayLog>` + index（`src/sim/replay.rs:1193–1200,1330–1356`），临时无帧不是终局：应明确区分「等帧／封口／失败」，用一段 startup + 追加帧 + ending，而非循环重读一个尚未闭合的 JSON。

## 10. 许可 — VERIFIED（文本）

- 代码 GPLv3；§7 附加条款禁止误报来源，修改版须标明已修改，不得冒充官方（`LEGAL.md:5–6,69–77`）。
- 不授予商标权；fork 用自己名字/标识、保留版权与许可声明，可如实注明基于 VERA20K（`LEGAL.md:46–67`）。
- 非商业是项目请求而非 GPLv3 禁令；官方服务器另有使用规则；不随包分发 EA 零售素材（`LEGAL.md:18–38,79–87,120–124`）。

## 对计划的影响

- **P1**：host 固定默认 `45 Hz / 22 ms`，由可信席位映射写 `owner`，不信任 bot 自报 House，另查 actor 权属；使用已接纳命令、帧 0 startup 和逐帧 hash。队列以公开 FactoryView 补足状态；为两席加入无头移动单位交付及回放测试。将联系人谓词及双席隔离测试提前至 P1，统一用于 View 与提交重查。
- **工具链**：优先锁定已实测可构建 core 的 Rust 1.98.0；坚持 1.95 则须先移植两行低位计算并重新跑构建/回放。
- **#8** 从「可能」改为确定：P1 先调用公开 core 基础动作检查，P5 完成完整共享裁决（如果 P1 基础动作已承诺光标等价，则该部分提前）。**删除 #9**：两席无头开局和发令均已通过，不改离线 UI。
- **新增 #10**：公开 FactoryView 暂停原因以保持 `resume` 契约；P1 若先只做基础生产，P5 开放 `hold/resume` 前完成。
- **#1/#2** 保留 P5，分别落在抵达分支和 `temporal_initiate_warp` 生效边界；未合入前不向 bot 启用对应特殊动作。
- **P2a / #3–4** 复用回放事务和 watch 的相机/视角 UI，新增增长输入源、等待和封口状态；逐帧校验后再切换视角，验证视角切换不扰动回放哈希。
- **P2b / #5–7** 复用隐藏窗口/readback，扩展命令时钟和任意帧输出；先验同 GPU/配置双跑 PNG，再谈无 surface 或跨 GPU 一致性。发布客户端采用 `ra-arena-viewer`，保留相应声明。
