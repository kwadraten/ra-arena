# 自适应 VERA 开发陪练

`native-vera` 用于战术压力测试。它有自己的指挥逻辑和引擎内置待遇，训练不要求双方条件对称。可以轮换国家和出生点、开启超武，或让两名 AI 结盟。选手仍使用正常的 Bot API。胜负不计入排名，不能据此认定通过经典冷酷验收。

## 安装

使用项目指定的 Rust 工具链、Git、Python 3.10+ 和自备零售素材。在仓库根目录运行以下命令。

```powershell
dotnet build dotnet/Arena -c Release
python tools/build-native-vera.py
```

只需要对战时加 `--host-only`。可用 `--archive <GitHub 源码 zip>` 代替下载，或用 `--prepare-only` 只准备并验证源码。设置 `CARGO_TARGET_DIR` 可把编译缓存放在空间充足的磁盘。脚本校验补丁后的文件树，若已有的 `runtime/vera-adaptive/source` 与预期不符，请先移走旧目录再重建。

## 开始训练

按 [C++ 提交说明](../../../docs/cpp-submission.md) 准备 `runtime/cpp-bots/contestant`，按 bot 支持的国家调整示例中的 `side`。单挑使用 [cpp-vs-vera.json](../../../examples/cpp-vs-vera.json)，冰天一对二使用 [cpp-vs-vera-team.json](../../../examples/cpp-vs-vera-team.json)。

```powershell
dotnet run --project dotnet/Arena -c Release -- run --config examples/cpp-vs-vera.json --out runs/vera-duel --game runtime/yr --review
dotnet run --project dotnet/Arena -c Release -- run --config examples/cpp-vs-vera-team.json --out runs/vera-team --game runtime/yr
```

仅支持 VERA 完整模式、非排名、无界面对局。单挑使用 `nativeAiSide` 和 `"nativeAiDifficulty": "vera"`，多席用 `lineup` 或 `fill` 的 `native-vera`，固定 AI 席的 `difficulty` 用 `vera`。同一局不能混用经典内置 AI。结果中检查 `ranked: false` 和 `nativeAiProof.difficulty: "vera"`。宿主会核对实际启用的自适应指挥器。缺少组件时直接报错。

## 复盘

```powershell
.\target\release\ra-arena-vera-adaptive verify --replay runs/vera-duel/replays/round-1.json --ra2-dir runtime/yr
.\target\fast\ra-arena-viewer-adaptive --replay runs/vera-duel/replays/round-1.json --ra2-dir runtime/yr
```

按 [观战器说明](../../../docs/vera-viewer.md) 重新构建常规宿主和观战器后，`verify` 和桌面 `--arena-replay` 也能根据新回放的版本标记转给同目录的自适应程序。缺少正确版本标记的旧实验录像请直接使用上面的专用播放器。仅支持赛后回放，不支持实时观战、控制管道或 `--video`。

Windows 桌面回放默认全图观战。按 Esc 或 F10 打开播放菜单，空格暂停或继续，减号和加号逐档调速，F1 到 F5 依次选 0.25×、0.5×、1×、2×、4×。实际速度受机器性能限制。可用方向键、右键拖动和小地图移动镜头。回放显示不改变对局视野或模拟状态。

## 版本来源

Modified build, based on [VERA20K 5659482](https://github.com/YuriPlanet/vera20k/tree/5659482509ef8fa90fda3abf5377962c9463bd5c)。`arena.patch` 为适配 RA Arena 的源代码差异，按 GPL-3.0-only 提供。独立工作区复用宿主代码，经典引擎仍使用仓库中的固定版本。运行产物与零售数据均不随源码分发。
