# C++ 陪练构建与复现

[Themelios、Stardust、Iron](../sparring/) 的 C++20 源码、清单和共享头文件都随仓库版本化。使用同一 Git 提交、同一构建版本、同一正版 YR 素材和地图、同一对局配置复验；不能拿不同输入的胜负或哈希直接作对照。构建产物、日志和回放只保留本地。

## Windows 双图七席基准

需要从本仓库构建的 `RaArena` 与 `ra-arena-vera`、主办方固定版本的 MSVC x64 工具链、Python 3、自备正版 YR 素材。先按[地图指南](matches.md#地图)准备经校验的 `plot` 与 `plot-ore`。评分专机不编译 bot；在外部构建机完成第一步后，按[交接规范](cpp-windows-deployment.md#2-外部构建与产物交接)导入暂存产物。

在 Windows 构建机的 x64 Developer Prompt 从仓库根目录运行（`--out` 必须不存在且父目录已存在）：

```powershell
New-Item -ItemType Directory -Force runtime | Out-Null
python tools/stage-cpp-sparring.py --out runtime/cpp-sparring
```

脚本生成 `themelios/`、`stardust/`、`iron/` 三份暂存产物，以及 `plot.json` 和 `plot-ore.json`。两张图均采用同一固定种子，配置为三支 C++ 陪练、四个内置 AI、无队伍、每 16 帧决策一次。待 VERA 与裁判就绪，在 Windows 自测环境运行：

```powershell
python tests/check-cpp-sparring.py --arena dotnet/Arena/bin/Release/net8.0/RaArena.dll --stage runtime/cpp-sparring --game runtime/yr --out runs/cpp-sparring-check --max-frames 14400
```

`--arena` 和 `--game` 可指向实际暂存位置，`--vera` 可覆盖 VERA 主机路径。省略 `--max-frames` 使用配置内 35 分钟的游戏时限。检查脚本验三席 AppContainer 启动、开局和交战指令、无弃权以及回放哈希。对比各图的 `manifest.json` 和 `results.jsonl` 中的配置、地图与规则哈希、工具链、状态哈希及按席指令统计；到达帧上限而无弃权是有效烟测，不是 bot 超限。重复运行请换新输出目录。

`--dev-zig PATH` 只适用于 Windows 开发烟测，不是正式 MSVC 出件。Linux 版本由 RunPod 构建，仅供可信开发自测，运行要加 `--allow-unsandboxed-cpp`，不参与 Windows 排名。构建脚本本身不是沙箱。

## 用陪练测试选手

在构建机的 staging 命令追加 `--contestant runtime/cpp-bots/contestant`，可生成 `challenge-plot.json` 和 `challenge-plot-ore.json`。每局 1 名选手、3 支 C++ 陪练和 3 个内置 AI，默认两轮、只记录选手本席 trace；陪练席的 `hidden` 让它们不能被选为本席 trace 的记录目标，并不表示源码私有。将这两份配置移到另一台机器时须调整 `contestant` 暂存路径。与[公开仅内置 AI 的选手自测](evaluation.md#4-双图自测)不同，此配置含版本化的 C++ 陪练。

正式复测须先满足 [Windows 隔离与复测门控](cpp-windows-deployment.md)，并显式加 `--trace none --ranked-cpp`，不要改成 `exe` 绕过隔离。其余常用场景见[遭遇战](../examples/iron-vs-brutal.json)、[八席混战](../examples/iron-plot-ffa-mixed.json)和[组队对局](../examples/maps/plot-iron-2v2-brutal.json)。它们指向暂存产物，不直接读取源码。
