# NexGen

用于 RA Arena 一对一对练的 Linux x86-64 原生移植版。裁判席位与握手名称均为 `NexGen`。只使用本席公开观测、当步合法指令和可选的开局静态地图。默认加载普通策略表。

## 致谢与许可

感谢 NexGen 原作者 [BringMe-The-Horizon](https://github.com/BringMe-The-Horizon/NexGen)（哔哩哔哩 @ [**TokidoSaya_彩**](https://space.bilibili.com/639738333/?spm_id_from=333.788.upinfo.detail.click)）开源决策系统、策略工作簿和计算内核。欢迎观看[作者的 NexGen 介绍视频](https://www.bilibili.com/video/BV1EU2ezhENP)。

同时感谢 shmocz 的 [ra2yrcpp](https://github.com/shmocz/ra2yrcpp) 与 [ra2yrproto](https://github.com/shmocz/ra2yrproto)，以及 RA Arena 与 VERA20K 的贡献者。

本移植基于 [NexGen ccf1bc8](https://github.com/BringMe-The-Horizon/NexGen/tree/ccf1bc8709245004c12434c5b4c24e7bb8fd08f5)，于 2027 年 1 月 1 日为 RA Arena 独立修改，按 [GNU GPL v3.0](LICENSE) 分发。第三方组件保留原有许可。移植范围、修改与来源见 [NOTICE](NOTICE.md)。本目录不含游戏素材。

## 移植范围与限制

**为遵守 RA Arena 的公平对战规则，本移植版没有移植需要侵入式修改游戏宿主的原版困难 AI。** NexGen 在竞技场中作为独立进程运行，只能通过[裁判协议](https://github.com/kwadraten/ra-arena/blob/main/docs/bot-protocol.md)接收本席信息、提交指令。它不能读取或改写宿主内存，也不能改变裁判执行的经济、生产、科技树和视野规则。

[上游难度配置](https://github.com/BringMe-The-Horizon/NexGen/blob/ccf1bc8709245004c12434c5b4c24e7bb8fd08f5/YURI/NexGen.ini#L7-L46)中的困难档依赖宿主提供免费生产、同类工厂复制出兵、跳过科技前置和跨阵营生产。上游各难度的额外反间谍、反幻影及隐形目标识别也未移植。配置原件随源码保留，修改这些开关不会给本席增加权限。

`--books` 只选择策略表及其适配方式。三种模式都使用同一套竞技场规则。

| 参数 | 可用行为 |
| --- | --- |
| `normal` | 默认使用普通策略表。 |
| `hard` | 原样加载困难策略表，供对照测试。开局直接要求核电站等尚不可建的目标时，建造序列可能停滞。 |
| `hard-legal` | 加载困难策略表，按本局规则逐步补齐固定开局所需的前置建筑。暂时无法取得跨阵营目标时，尝试本阵营同职能建筑。 |

精确路径、装填时机、在途伤害和部分驻军状态需要依据公开信息估算。**对局成绩只代表本移植版在所选策略表、地图和裁判设置下的表现，不能用来评价原版困难 AI 的完整实力。**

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
