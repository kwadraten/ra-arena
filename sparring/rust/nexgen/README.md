# NexGen

用于 RA Arena 一对一对练的 Linux x86-64 原生移植版。裁判席位与握手名称均为 `NexGen`。只使用本席公开观测、当步合法指令和可选的开局静态地图。默认加载普通难度。

## 致谢与许可

感谢 NexGen 原作者 [BringMe-The-Horizon](https://github.com/BringMe-The-Horizon/NexGen)（哔哩哔哩 @ [**TokidoSaya_彩**](https://space.bilibili.com/639738333/?spm_id_from=333.788.upinfo.detail.click)）开源决策系统、策略工作簿和计算内核。欢迎观看[作者的 NexGen 介绍视频](https://www.bilibili.com/video/BV1EU2ezhENP)。

同时感谢 shmocz 的 [ra2yrcpp](https://github.com/shmocz/ra2yrcpp) 与 [ra2yrproto](https://github.com/shmocz/ra2yrproto)，以及 RA Arena 与 VERA20K 的贡献者。

本移植基于 [NexGen ccf1bc8](https://github.com/BringMe-The-Horizon/NexGen/tree/ccf1bc8709245004c12434c5b4c24e7bb8fd08f5)，于 2027 年 1 月 1 日为 RA Arena 独立修改，按 [GNU GPL v3.0](LICENSE) 分发。第三方组件保留原有许可。移植范围、修改与来源见 [NOTICE](NOTICE.md)。本目录不含游戏素材。

## 建立对局

从本目录执行。需要已构建的 RA Arena 裁判与 VERA 主机、已授权的本地尤复数据、相同版本的规则与地形控制 INI、Rust 和 Cargo、protoc、g++、ar 以及 Python 3.11 或更新版本。将下面的路径替换为本机路径。对手 Buro 可从 RA Arena 的 [buro-dev 分支](https://github.com/kwadraten/ra-arena/tree/buro-dev/sparring/rust/buro) 单独构建。

~~~bash
export RA=/path/to/ra-arena
export BURO=/path/to/buro-bot
export INI=/path/to/ini-with-terrain-definitions
export PLAYER="$RA/runtime/nexgen"
export MAPS="$RA/runtime/nexgen-maps"
export CARGO_TARGET_DIR="$RA/runtime/nexgen-build"
./build.sh "$PLAYER" "$INI"
python3 -B prepare_map.py "$RA" "$MAPS" --ini "$INI" XMP32S8.MAP PCOFDUNE.MAP
python3 -B smoke.py --maps "$MAPS" --board XMP32S8.MAP --nexgen "$PLAYER/nexgen-arena"
python3 -B duel.py --root "$RA" --maps "$MAPS" --nexgen "$PLAYER/nexgen-arena" \
  --buro "$BURO" --board XMP32S8.MAP --spawns 0 6 --country 8 --seed 314159 \
  --out "$RA/runs/nexgen-ice-01" --diagnostics --review
~~~

- `$RA` 下需要 `runtime/yr`、`ini/rulesmd.ini`、`ini/artmd.ini` 和原仓库的 `third_party/vera20k/tools/mix_reader.py`。`$INI` 内除同版规则和美术索引外，还要有对应地图的地形定义，如 `snowmd.ini` 和 `desertmd.ini`。已有地形缓存可向读图器传 `--terrain`。
- 脚本只适用于本地可信可执行文件。它启用 `--allow-exe-bots`，本地原生进程不受正式参赛沙箱隔离。对局结束后独立重演，核对阵容、构建摘要、地图、种子、胜方及状态哈希。核对成功才写入 `score.json`。每次运行需使用新输出目录。
- `--flip` 交换两方起点。`--rival-country` 可指定对手国家。`--no-map` 让双方停用预读。`--roster` 保存 NexGen 本席的公开对象采样，可用 `audit_view.py` 分析别名变化。
- 将 `duel.py` 换成 `series.py`，保留 `--root`、`--maps`、`--nexgen`、`--buro`、`--out`，即可在冰天雪地的 0、6 号出生点做十国镜像换边。单局默认每步 CPU 600 毫秒，系列对局默认每席另有整局 20 秒超额储备。指定 `--bank 0` 可关闭储备。
- `./test.sh "$PLAYER" "$MAPS"` 运行协议、策略、科技树、C++ 与 Rust 回归测试。部分上游用例依赖未随仓库发布的 `NX_EVIDENCE` 录像，脚本会报告缺失情况。

## 决策与执行

- **战略**。使用 ModeSelect、DevMode、UnitScore 与 CounterProduction，根据经济、敌方兵种和已有兵力选择建造与反制计划。
- **战役**。根据矿区、地形连通性和战场压力安排展开、扩张、编队和特殊任务。开局地图与对手使用同一份公开输入，静态目标需要重新确认。
- **战术**。使用 Maneuver、Defense、SpecialTasks 和原生战斗估值处理集火、撤离、驻军与渗透。所有动作共用一个输出通道，并跟踪裁判回执和可见状态变化。

| `--books` | 行为 |
| --- | --- |
| `normal` | 默认普通策略表。 |
| `hard` | 未修改的困难表，仅用于观察原版宿主依赖，可能卡在首项。 |
| `hard-legal` | 使用相同困难表，按当前规则展开固定开局的建筑前置。暂时不可达的跨阵营目标可改用本阵营同职能建筑。 |

三种模式都遵守裁判给出的科技、资金与视野。上游宿主的免费生产、复制出兵、跳过科技和额外识别能力均未移植。路径探测、战斗计时、伤害预测与部分部队状态由公开信息估算。移植版的实测成绩只能代表相应的 Arena 构建。
