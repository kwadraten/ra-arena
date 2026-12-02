# C++ 陪练构建与复现

[Themelios、Stardust、Iron、Turtle](../sparring/) 的 C++20 源码、清单和共享头文件都随仓库版本化。复验时使用同一 Git 提交、构建版本、正版 YR 素材、地图和对局配置。构建产物、日志和回放只保留本地。

## Windows 四图 1v1 基准

需要从本仓库构建的 `RaArena` 与 `ra-arena-vera`、主办方固定版本的 MSVC x64 工具链、Python 3、自备正版 YR 素材（正式 1v1 评测使用 `ice`、`hail-mary`、`egypt`、`dune` 四张正版零售地图，无需额外社区地图）。评分专机不编译 bot；在外部构建机完成第一步后，按[交接规范](cpp-windows-deployment.md#2-外部构建与产物交接)导入暂存产物。

在 Windows 构建机的 x64 Developer Prompt 从仓库根目录运行（`--out` 必须不存在且父目录已存在）：

```powershell
New-Item -ItemType Directory -Force runtime | Out-Null
python tools/stage-cpp-sparring.py --out runtime/cpp-sparring
```

脚本生成 `themelios/`、`stardust/`、`iron/` 和 `turtle/` 暂存产物，以及基于四支陪练 bot 的 1v1 循环配置 `1v1-ice.json`、`1v1-hail-mary.json`、`1v1-egypt.json`、`1v1-dune.json`（不含内置 AI，默认开启快速游戏与基地重新部署）。同时保留历史八席配置 `plot.json`、`plot-ore.json`、`all-sparring-plot.json` 和 `all-sparring-plot-ore.json`。所有配置默认每 16 帧决策一次。

```powershell
python tests/check-cpp-sparring.py --arena dotnet/Arena/bin/Release/net8.0/RaArena.dll --stage runtime/cpp-sparring --game runtime/yr --out runs/cpp-sparring-check --max-frames 14400
```

附加 `--all-sparring` 会复验两张图的八席全陪练配置。观战时将对应配置传给 `RaArena run --mode spectate`。脚本检查逐席阵容、八个出生点、C++ 席的 AppContainer 启动、开局与交战，以及回放哈希。省略 `--max-frames` 时使用配置内的 35 分钟游戏时限。重复运行请指定新输出目录。

`--arena` 和 `--game` 可指向实际暂存位置，`--vera` 可覆盖 VERA 主机路径。对比各图的 `manifest.json` 和 `results.jsonl` 可核对配置、地图与规则哈希、工具链、状态哈希及逐席指令。到达帧上限且没有弃权可作为烟测结果。

追加 `--native-duels --map plot-ore` 会让三支陪练分别和内置 Hard AI 单挑。脚本确认对手身份和难度，要求陪练完成开局并对可见敌方目标发出攻击指令，同时校验回放。可以用 `--bot stardust` 只复验一支陪练，或用 `--map ice` 复验水陆地图。

`--dev-zig PATH` 只适用于 Windows 开发烟测，不是正式 MSVC 出件。Linux 版本由 RunPod 构建，仅供可信开发自测，运行要加 `--allow-unsandboxed-cpp`，不参与 Windows 排名。构建脚本本身不是沙箱。

## Turtle 1v1

暂存目录中的 `turtle-vs-iron-urban.json` 和 `turtle-vs-iron-b2.json` 分别使用城市突击战和 B2。Turtle 选法国，Iron 选伊拉克。每张图使用同一种子换边对局，每局上限 15 游戏分钟。

```powershell
dotnet dotnet/Arena/bin/Release/net8.0/RaArena.dll run --config runtime/cpp-sparring/turtle-vs-iron-urban.json --out runs/turtle-urban
```

## 用陪练测试选手

在构建命令追加 `--contestant runtime/cpp-bots/contestant` 可生成 `challenge-1v1-ice.json`、`challenge-1v1-hail-mary.json`、`challenge-1v1-egypt.json` 和 `challenge-1v1-dune.json`。每份配置均为 1v1 对局，由选手分别迎战 `themelios`、`stardust`、`iron`、`turtle` 四支 C++ 陪练（不使用内置 AI），默认开启快速游戏与基地重新部署、两轮换边并记录选手席的 trace。移到另一台机器时须调整 `contestant` 暂存路径。

正式复测须先满足 [Windows 隔离与复测门控](cpp-windows-deployment.md)，并显式加 `--trace none --ranked-cpp`，不要改成 `exe` 绕过隔离。其余常用场景见[遭遇战](../examples/iron-vs-brutal.json)、[八席混战](../examples/iron-plot-ffa-mixed.json)和[组队对局](../examples/maps/plot-iron-2v2-brutal.json)。它们指向暂存产物，不直接读取源码。
