# 私有 C++ 陪练部署（仅主办方）

Themelios、Stardust、Iron 的 C++ 源码和共享头文件由主办方保存在 `sparring/cpp/`，不随选手工作区或评测 Git 仓库分发。公开练习只使用选手自己的 staging 与引擎内置 AI。不要用可读目录、调试文件或完整运行目录向选手提供私有陪练；staging 本身不防逆向，只保留在受控环境。

## 生成 staging 与双图烟测

在持有私有源码的外部 Windows 构建机上，初始化 MSVC x64 后从项目根目录运行。`--out` 必须尚不存在且父目录已存在。

```powershell
New-Item -ItemType Directory -Force runtime | Out-Null
python tools/stage-cpp-sparring.py --out runtime/cpp-sparring
```

按[交接规范](cpp-windows-deployment.md#2-外部构建与产物交接)校验并导入 Win64 staging；不要把私有源码复制到裁判机。下列是在裁判机有预部署 `RaArena` 和 VERA 主机、从裁判部署根目录运行的不排名验收示例：

```powershell
RaArena run --engine vera --mode headless --timing lockstep --trace none --config runtime/cpp-sparring/plot.json --out runs/sparring-plot
RaArena run --engine vera --mode headless --timing lockstep --trace none --config runtime/cpp-sparring/plot-ore.json --out runs/sparring-plot-ore
```

工具生成 `themelios/`、`stardust/`、`iron/` 暂存目录（每个含二进制、`bot.json` 和 `build.json`），以及同级的 `plot.json` / `plot-ore.json`（三支私有陪练、四个内置 AI）。先按[地图指南](matches.md#地图)布置双图。`--dev-zig PATH` 仅供可信主办方在 Windows 做不排名的开发烟测；不等同正式 MSVC 构建与隔离验收。Linux 版本仅可信本机调试且需 `--allow-unsandboxed-cpp`。脚本不启动比赛、不自动申请排名、不构成独立的构建隔离。

## 用私有陪练测试选手

在 staging 命令追加 `--contestant runtime/cpp-bots/contestant`，可额外生成 `challenge-plot.json` 和 `challenge-plot-ore.json`。每局是 1 名选手、3 支私有 C++ 陪练（隐藏席）和 3 个内置 AI，默认两轮并只记选手的本席 trace。与[选手公开自测](evaluation.md#4-双图自测)的 1 名选手 + 6 个内置 AI 不同，这两份配置只在主办方环境使用。通过隔离验收后若用于正式复测，`run` 须显式加 `--trace none --ranked-cpp` 并满足其他复测门控。

主办方单席、混战、组队与地图对照例子：[冷酷遭遇战](../examples/iron-vs-brutal.json)、[八席混战](../examples/iron-plot-ffa-mixed.json)、[1 对 7](../examples/iron-plot-1v7-mixed.json)、[2 对 2](../examples/maps/plot-iron-2v2-brutal.json)、[冰天雪地](../examples/maps/ice-iron-vs-brutal.json)、[B2](../examples/maps/b2-iron-vs-brutal.json)。这些配置引用 `runtime/cpp-sparring/iron` staging，而不是源码；若 staging 用了不同目录，修改配置中的相对路径。赛事配置用 staged `cpp`，不要改成 `exe` 绕过隔离。配置内隐藏席不生成本席 trace；运行结果只供主办方按仓库准则管理。
