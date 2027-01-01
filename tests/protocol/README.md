# RA Arena 协议兼容性基线

[运行命令](../../tools/protocol-codegen/README.md)覆盖 C# 裁判、Rust host、单头文件 SDK 和生成器。这里的样例均为合成数据。`view4.json` 为一行完整的 JSON 观测，`view4.hex` 为独立按小端布局构造的同一帧，含 ASCII 帧头和换行。`view1.hex`、`view2.hex` 去掉地图、盟友和倒计时，VIEW1 还省略星级。`view3.hex` 不带倒计时。`grid1.hex` 用 JSON 元数据和位图表示完整观测。这些向量不由生成器更新。带有 `matchInfo` 时，VIEW1–4 和 GRID1 均回退到完整 JSON。

`match_cache.cpp` 与 WASM worker 的席位测试分别注入重复类型的全量快照和增量。两端都应拒绝整批更新，保留上一次成功的修订号与类型，再接收同一基线上的合法增量。

`scenarios.json` 由 .NET 自测与 Rust 主机单测共用，覆盖版本、缺省阶段、显式空数组、期限和目标边界。`test_codegen.py` 在临时副本修改观测字段和阶段限制，先检查 `--check` 列出过期文件且不改写，再重新生成并验证。

| 数据或规则 | host 与裁判 | 选手接口与检查 |
| --- | --- | --- |
| 席位与时钟 | `view.rs` 输出本席 VR1，`NativeView.Filter` 投影 `players`、`frame`、`rally`，裁判提供 `tick`、`maxOrdersPerStep` | `BinaryBotView` 与 SDK `view_decoder` 按 tick、frame、上限、集结点、经济、各行数组、位图读写 |
| 对象与地形 | `NativeView` 分开本方单位、建筑、敌军、中立建筑、盟友和地形。别名只按当步快照授权 | VIEW2 追加己方单位星级，VIEW3 追加盟友和探索地图，VIEW4 追加本席超武计时，VIEW5 追加敌方公开计时和投射体。旧格式无法承载探索地图或非空计时器时回退到 JSON |
| 生产与候选 | host 发布订单，裁判提供 `production`、`actions` 和当步 ID | `BotReply.ResolveOrders` 按生产类别、对象、墙格或本席超武通道去重。空数组与单个 wait 等价 |
| 参数化请求 | `actions.rs` 计算能力，`view.rs` 输出 c 行。全局 24 种，单行上限 19，之后再检查执行者类型。当前单位有 19 种潜在能力，建筑有 5 种 | `NativeView.ResolveRequest` 检查 tick、能力、对象和坐标。march 系列和两类坐标强攻仅在缺少探索地图时要求实时地形样本。多点行军逐点检查，最多 6 个地格，共享的排队节点不可分叉。超武看 `superweapons`，计时器不授权 |
| 执行 | `protocol.rs` 按 scope 解码数字参数，`View::offers` 和 `Checks` 复核 | SDK 构造器只拼接请求。候选和请求都不保证实际执行 |
| 进程消息 | `BotProtocol` 限制 UTF-8 行长，`BotSession` 先发 BOOT 并要求 ready v2，随后接收 act 或 error | `SelfTestBot`、`BotPackagingTest` 和 `ProtocolTest` 覆盖 EOF、换行、握手、错误分类与批量互斥。SDK 忽略未知观测字段，裁判拒绝未知回复字段 |

`ProtocolTest` 逐字节检查裁判编码和 JSON 回退。`check_sdk.py` 将五个固定二进制帧和带未知字段的 JSON 连续送入同一个 C++ 进程，检查握手、解码结果与请求串。

在有本地 Git 历史、.NET 8 和 clang++ 的环境里运行 `python tests/protocol/check_legacy.py`。脚本从 `31235edd7` 导出旧裁判、共享代码和旧 C++ 头文件到临时目录，仅在旧版自测中加入五种编码的逐字节断言。旧 SDK 通过相同的字段探针读取五个二进制帧与带未知字段的 JSON。该检查需要旧提交，浅克隆的常规 CI 仍直接使用冻结样例。

## 观测字段对照

第一列逐项对照 [BotView 定义](../../protocol/types.toml)。表中行号标记来自 [VR1](../../docs/vera-protocol.md)，由 host 的 `view.rs` 输出、`NativeView.cs` 解析和投影。最后一列给出 [VIEW 布局](../../protocol/transport/view.toml) 的最低版本，`BinaryBotView` 写入，C++ 的 `ra_arena_bot.hpp` 读取。JSON 的字段名保持原样，GRID1 将实时地形另存为位图。

| BotView 字段 | 来源与约束 | C++ 最早读取格式 |
| --- | --- | --- |
| `tick` | 裁判决策序号，act 必须回传本步值 | VIEW1 |
| `frame` | VR1 表头的已推进逻辑帧数 | VIEW1 |
| `rally` | 裁判给出的两个格坐标 | VIEW1 |
| `units` | u、o、c 行，使用本方别名和本步能力。星级从 VIEW2 开始 | VIEW1 |
| `economy` | p 行，资金、发电和用电。无记录时缺省 | VIEW1 |
| `buildings` | o、c 行，本方建筑与可用的建筑能力 | VIEW1 |
| `terrain` | t、r 行维护当前地形样本，位图无法表达时回退 JSON | VIEW1 |
| `enemies` | e 行，可见敌方联系人，量化血量 | VIEW1 |
| `actions` | a 行，本步候选。由裁判建立候选 ID 和原始命令的映射 | VIEW1 |
| `production` | q 行，按生产类别和型号列出进度、状态及排队数 | VIEW1 |
| `neutralBuildings` | n 行，可见的中立建筑使用独立别名 | VIEW1 |
| `maxOrdersPerStep` | 裁判解析的本步指令上限，缺省为 1 | VIEW1 |
| `superweapons` | w 行，只有当前可用的类型和目标形式可用于发射请求 | VIEW1 |
| `players` | P 行，包含已败北席位，名册独立于当前联系人 | VIEW1 |
| `allies` | L 行，随探索底图提供。无底图且有盟友行时拒绝输入 | VIEW3 |
| `exploredTerrain` | M、m 行。仅有 M 时是空数组，仍可请求向未采样格行军 | VIEW3 |
| `superweaponTimers` | W 行，仅表示计时。空数组允许旧版编码，非空且版本不足时回退 JSON | VIEW4 |
| `matchInfo` | MATCH 与 RULES 或 RULESET 经裁判投影的公开快照或增量，出现时整帧使用 JSON | JSON |
| `enemySuperweaponTimers` | 敌方公开的超级武器倒计时，旧版遇到非空数组回退 JSON | VIEW5 |
| `enemyProjectiles` | 当前可见的敌方投射体采样，旧版遇到非空数组回退 JSON | VIEW5 |
| `orderResults` | 上次决策的逐条提交、接纳与拒绝反馈 | JSON |
| `placeable` | 本席放置候选的补充索引和建造预览 | JSON |
| `terrainStatus` | 采样覆盖和降级标志 | JSON |
| `obstacles` | 可见采样外障碍格与标志 | JSON |
| `identityEvents` | 本席身份覆盖区间与形态转换 | VIEW7 |
| `productionJobs` | 本席生产实例及交付 | VIEW7 |

`BotSession.EncodeObservation` 处理版本协商与回退。`protocol.rs` 解码的订单仍须经 `View::offers` 与 `actions.rs` 复核。能力词表和行上限的独立约束见上表及 [VR1 定义](../../protocol/transport/vr1.toml)。

## 候选授权

`candidates.json` 每行给出 VR1 动作名、合法参数和非法参数。测试使用同一份合成的 V6 观测，逐项验证投影和拒绝结果。生成器测试将动作名与 `actions.toml` 的候选逐一核对。测试向量独立维护，新增候选须同时给出正例和反例。

## 地图与目录

`maps/catalog.json` 手写两份同名合成地图的完整预期声明、起点和座位上限。Rust 测试用引擎读取两个 YRM 头，并逐字段核对结果。切换 Battle、Naval War、Duel 时，`layers` 提供三个不同规则包。`opening` 使用合成摘要，不含真实素材。目录保留位 2 对应起点 1。C# 自测直接用同一组快照验证队列轮换、公开投影和选项冲突，另测重复坐标、编号缺失与旧主机格式。

## 标准模式

`modes.json` 是同一合成地图上的四份独立首帧。两个 SDK 包使用相同的数据。运行 `python tests/protocol/check_sdk.py` 检查 C++ 缓存。运行 `python tests/protocol/check_moonbit.py --worker WORKER.exe` 检查 MoonBit 生产选择及未知规则回退。

在 Windows 构建 Release 版 RaArena、VERA host 和 Wasm worker，准备本机游戏素材、已构建的 C++ 示例目录和 MoonBit 开局模块后运行以下命令。

```powershell
python tests/wasm/check_modes.py --arena RaArena.exe --host ra-arena-vera.exe --game GAME_DIR --cpp STAGED_CPP_DIR --module opening.wasm
```

测试在临时目录运行十二局非排名对局，覆盖 Isle of War 和 Depth Charge，固定种子，交换起点，分别检查生产、移动、按席增量及去除模块后的回放。每局主动限制到 2400 帧，预期返回码为 2。该用例不验证正常胜负。

同一命令加 `--variants` 可单独测试本机已安装的 `plot` 和 `plot-ore`。测试核对地图摘要、实际重部署设置、2 或 4 个参赛席加一个固定 AI、跨局轮换、积分排除及回放复算。

`check_modes.py` 还核对模式预检、manifest 和每轮配置的规则层。它分别篡改模式行、覆盖文件名、文件摘要及包含文件列表，检查启动与带配置回放验证均失败，并验证旧配置兼容性。

使用与 `check_modes.py` 相同的五个路径参数运行 `tests/wasm/check_defense.py`。测试先独立加载地图及规则，再检查规则不匹配、直接坚守、分阶段坚守、角色互换，以及修改胜者或移除裁决记录后的验证失败。

## 引擎与回放回归

设置 `RA2_DIR` 指向本机零售游戏目录后运行以下测试。spike 在 15 Hz 和 45 Hz 下分别复算 421 帧。host 测试还检查规则开关的状态哈希、指令归属复核和增长流结束状态。

```powershell
cargo test --release --locked -p vera-p0-spike --test retail -- --ignored
cargo test --release --locked -p ra-arena-vera --test retail -- --ignored --test-threads=2
```

在 Windows 上准备 `tests/wasm/sell-cpp` 的本地构建，使用支持离屏渲染的播放器检查终局回放。测试切换席位和观察者视角，核对哈希、画面差异、三帧 BGRA 长度以及视频首帧与单张截图是否一致。省略 `--viewer` 时只检查裁判与 host。

```powershell
python tests/wasm/check_terminals.py --arena RaArena.exe --host ra-arena-vera.exe --game GAME_DIR --cpp STAGED_SELL_CPP_DIR --viewer ra-arena-viewer.exe
```

## 混排赛季回归

用 `tools/build-cpp-bot.py` 构建 `tests/wasm/sell-cpp` 到本地新目录。夹具故意卖掉唯一基地，用于在短局内验证换位后胜方与积分方向。准备好 Windows Release 裁判、EloService、host、worker 和本机 MoonBit 工具链后运行以下命令。

```powershell
python tests/wasm/check_mixed.py --mode all --arena RaArena.exe --elo RaArenaElo.exe --host ra-arena-vera.exe --game GAME_DIR --cpp STAGED_SELL_CPP --toolchain MOON_HOME
```

脚本先用无效的混排参数检查 EloService 是否支持混排，未识别时停止。基准局以外的赛季进程都以临时目录为工作目录。该测试分别运行 Battle、Naval War、Duel 和 Meat Grinder。每个模式覆盖不计分基准局、双向资格赛、独立计分和帧上限不足以授予资格的情形。拒绝测试包括构建不匹配、CPU 及隔离绕过、错位、资格记录跨模式复用、修改赛报和回放。最后删除临时模块后复核胜方。真实赛季与提交目录不参与测试。

用[审核版本的 MPMaps.ini](https://raw.githubusercontent.com/CnCNet/cncnet-yr-client-package/70be34cc6924859aceab2cb10b4feb7086835686/package/INI/MPMaps.ini) 和本机游戏数据执行目录预检回归。保留下载文件原始字节，不把目录和地图加入仓库。

```powershell
python tests/wasm/check_catalog.py --arena RaArena.exe --host ra-arena-vera.exe --game GAME_DIR --ini MPMaps.ini --land-rush "Land Rush.ini"
```

覆盖目录预留位、四种模式的开局和回放复核、错误摘要、起点不匹配、未支持的强制选项，以及有启动行但目标未知的合成模式。

### 规则表分块

`python tests/wasm/check_chunks.py --arena RaArena.exe --host ra-arena-vera.exe --game GAME_DIR` 仅在临时目录使用本机游戏数据。它逐席比较旧单行包、分块重组和裁判实际发送的公开类型。裁判自测另行拒绝跨席、缺块、错序、重复、错误长度、无效编码及摘要不匹配。

`protocol/transport/rules.toml` 定义 host 到裁判的私有传输。显式模式下，host 声明 `rule-chunks-v1` 且配置启用 `ruleChunks` 后，超过 2048 字节的单次更新按原始 UTF-8 每块 2048 字节切分，最后一块可短。头行按席号、原始字节数、块数、SHA-256 依次声明，最多 128 块。块号从 0 连续递增，数据使用小写十六进制。整个更新复用该次观测的读取截止时间，验证完成后才更新本席缓存。未协商时保持原单行限制。此过程不触发选手回调，选手端仍按现有观测大小与计时限制处理。

选手侧用 `tests/protocol/observation_chunks.py` 为 C++ 与 Wasm 构造同一批独立的分块向量。分别由 `check_sdk.py` 和带 `--worker` 的 `check_moonbit.py` 调用。覆盖跨 UTF-8 字符切分、摘要填充边界、正文上限、非规范数字、截断、乱序、重复、错误字节和缺块。错误用例要求在首次策略答复前直接返回协议错误。

运行上面的 `check_chunks.py` 时增加 `--cpp STAGED_SELL_CPP`，使用本次 SDK 重新构建的 `tests/wasm/sell-cpp`。测试核对 Windows 隔离进程收到的首步 JSON 和块数，验证 Wasm 的下一次无更新决策不分块。

### WASM 本席授权与重新部署

使用本机游戏资源、当前 Release 裁判和 worker 运行。测试从本机提取地图，在临时副本给基地添加快速充能的伞兵能力。两局均关闭房间超武并开启迷雾，分别关闭和开启重新部署。模块只在目标尚未探索时发令。测试检查回执、收起建筑的条件和回放复算。

```powershell
python tests/wasm/check_grants.py --arena ARENA_EXE --host HOST_EXE --game GAME_DIR --toolchain MOONBIT_HOME
```

`protocol/generated/wasm-abi.json` 的 `support` 逐项记录上游编号的支持状态和未启用原因。修改映射后运行 `python tools/protocol-codegen/generate.py --check`、`python tests/protocol/test_codegen.py` 和 `cargo test --release --locked -p ra-arena-wasm-worker`。

### 赛后 JSON 复盘

使用和 check_modes.py 相同的五个路径参数运行 tests/wasm/check_review.py。测试对比开启与关闭复盘的最终哈希和逐步观测，核对显式与默认模式、内置 AI、快照与指令分页、统计、独立复盘包，以及排名、隐藏席、篡改和未完成局的拒绝路径。

~~~powershell
python tests/wasm/check_review.py --arena ARENA_EXE --host HOST_EXE --game GAME_DIR --cpp STAGED_CPP_DIR --module OPENING_WASM
~~~

### 双席迷雾差分

在 Windows 上用当前 C++ SDK 构建 `tests/wasm/fog-cpp`，用 MoonBit SDK 构建 `minimal.wasm`，再运行以下命令。

```powershell
python tests/wasm/check_fog.py --arena ARENA_EXE --host HOST_EXE --game GAME_DIR --cpp STAGED_FOG_CPP --module MINIMAL_WASM
```

在 XMP02T2 上逐席固定视角，切换己方语言及雾中对手是否展开基地车。8 局分别验证双方实际建筑、全局哈希、无接触、连续规则版本、每步原始观测字节、块数和动作回执。仅将合法等待的 `"wait"` 与空数组视作同一答复。计费与查询游标另由 worker 单元测试验证。

### 低资金下的生产条件

使用当前 C++ SDK 构建 `tests/wasm/access-cpp`，将 MoonBit 工具链加入 PATH，运行以下命令。

```powershell
python tests/wasm/check_access.py --arena ARENA_EXE --host HOST_EXE --game GAME_DIR --cpp STAGED_ACCESS_CPP
```

测试在临时目录用独立 SDK 包编译 `access.mbt`。双方以 1000 资金进入同图 Battle、Duel 和 Naval War，分别核对 MTNK 的科技限制、未满足的前置条件、足够支付 MTNK 但不足以支付 CARRIER 的余额，以及 ADOG 的开局资格。双方都通过检查后才会展开基地车。每种模式互换语言，固定玩家名和起点，比较同席首帧。

### Windows 隔离进程的资源与裁决对照

用本次 Release 构建的裁判、Wasm worker 和 host，在本机素材目录执行。先用标准构建工具将 `tests/wasm/limits-cpp` 编译到新的暂存目录。测试只使用临时对局目录。

```powershell
python tests/wasm/check_worker.py target/release/ra-arena-wasm-worker.exe
python tests/wasm/check_sandbox.py --arena ARENA_EXE --host HOST_EXE --game GAME_DIR
python tests/wasm/check_limits.py --arena ARENA_EXE --host HOST_EXE --game GAME_DIR --cpp STAGED_LIMITS_CPP --toolchain MOON_HOME
```

- C++ 夹具用开局资金选择用例。步间测试中，第一席先回复，第二席等待，第一席在下一份请求到达前额外使用 250 ms CPU。100 ms 的单步额度应导致超限。加一秒储备后，正常等待继续，错误回复仍判协议错误。
- 双语言对照覆盖等待、忙循环、运行错误、协议错误、32 MiB 内存增长和分配失败。C++ 通过 Job 限制拒绝 300 MiB 分配，Wasm 另核对 32 MiB 线性内存边界。对三条命令分别用上限三和二运行，超限时整批丢弃。
- 首步回调分别在 `vera_init`、`on_scenario_start` 忙循环，帧回调为空，仍应计入首步 CPU。另有一个有限次循环，独立进程触发操作保护，托管进程应能在 600 ms CPU 内完成。该项受机器性能影响，测试时不要禁用 CPU 限制。
- 本地 worker 命令行显式指定模块时使用独立保护额度。裁判对隔离的 Wasm 进程传入固定的 `--arena` 并只加载同目录快照。此模式依赖进程 CPU 与墙钟监督。本机自测不要单独调用此模式。

## WASM 能力表

`test_codegen.py` 独立核对命令编号、查询映射和未开放符号的状态。`check_moonbit.py --worker <worker>` 将选手包与编译后的 worker 对照，再用同一模块检查五个共享模式类的 ID 和缺少扩展时的降级。合成观测只验证查询行为。模式实局资格另由混排策略与对局回归验证。

## 同帧查询对照

运行 `python tests/protocol/check_parity.py --worker WORKER.exe` 需要 clang++ 和 MoonBit。CI 的 `--cpp-only` 分支只核对 C++ 结果。两个探针把规则、可见对象及格子查询的结果编码为合成移动坐标，逐步对照独立预期，不执行移动。用例覆盖首帧、安静帧、增量、失视、恢复、完整替换和切换模式。每步重复查询 1 次和 8 次，检查结果、帧号、回调顺序以及重复运行的操作数。

独立运行 `ra-arena-wasm-worker bot.wasm --measure` 会向标准错误逐步输出成功回调的名称和操作数。正常协议输出不变，托管入口不接受这个选项。C++ 记录查询区间的耗时，WASM 记录整个回调的操作数。两种量纲不可直接换算，正式裁判仍使用进程 CPU 计费。

VIEW5 在 VIEW4 的计时器与地形之间增加敌方公开计时和投射体。冻结向量见 `view5.hex`。运行 `python tests/protocol/check_sdk.py` 检查八项开关的 256 种组合。VIEW6 的 `view6.hex` 同时覆盖移动中的载具、舱内乘员别名、补弹中的飞机以及可选布尔字段的三种取值。VIEW7 的 `view7.hex` 和 `view7.json` 覆盖转换、建筑成员与生产交付。


## 实战重建和容量回归

在仓库根目录准备好 Windows x64 的裁判、VERA 主机、零售素材，以及 `runtime/probe` 下的探针机器人。每次使用新的输出目录。脚本比较每帧状态哈希、观测摘要、容量告警和篡改检测。使用 `--review` 时还检查精确帧、事件顺序和分页筛选。

```powershell
python tools/build-cpp-bot.py --bot tests/protocol/visuals --out runtime/probe
$common = @('--arena', $arena, '--host', $hostExe, '--game', 'runtime/yr')
python tests/check-observations.py @common --out runs/compare --modes none compact own --repeat 3
python tests/check-observations.py @common --out runs/battle --modes compact --vision 00 --battle --review --frames 3600
python tests/check-observations.py @common --out runs/teams --eight teams --vision 00 --modes compact --frames 320
python tests/check-observations.py @common --out runs/frequency --intervals 16 8 6 4 --frames 480 --fixed-budget --modes none
```

`--vision` 第一位是黑幕，第二位是战争迷雾。`--eight ffa` 使用八人混战。`--fixed-budget` 随间隔按比例调整每步 CPU 额度和下单数。要测不同采样相位的捕获率，把 `RA_ARENA_SAMPLE_RUN` 设为上述 `runs/battle/16-compact-0` 的绝对路径，在主机测试中单独运行忽略的 `visible_projectile_sampling_by_phase`。只输出汇总计数。

在 MSVC 开发环境中，使用延迟首步的测试 Bot 核对分片、VIEW5 切换、跳步和复跑。显式传入 `--probe runtime/probe` 时才会启用对应的分片与 VIEW5 断言：

```powershell
python tests/check-observations.py @common --out runs/probe --probe runtime/probe --vision 00 --intervals 8 --frames 320 --modes compact --realtime --review
```
