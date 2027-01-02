# NexGen

用于 RA Arena 一对一对练的 Linux x86-64 原生移植版。裁判席位与握手名称均为 `NexGen`。只使用本席公开观测、当步合法指令和可选的开局静态地图。默认加载普通策略表。

## 致谢与许可

感谢 NexGen 原作者 [BringMe-The-Horizon](https://github.com/BringMe-The-Horizon/NexGen)（哔哩哔哩 @ [**TokidoSaya_彩**](https://space.bilibili.com/639738333/?spm_id_from=333.788.upinfo.detail.click)）开源决策系统、策略工作簿和计算内核。欢迎观看[作者的 NexGen 介绍视频](https://www.bilibili.com/video/BV1EU2ezhENP)。

同时感谢 shmocz 的 [ra2yrcpp](https://github.com/shmocz/ra2yrcpp) 与 [ra2yrproto](https://github.com/shmocz/ra2yrproto)，以及 VERA20K 的贡献者。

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

## 开图与敌情

启用预读时，NexGen 用公开地形判断陆路是否相通。双出生点地图可以直接推断对侧起点，多出生点地图只采信仓库[公开对位表](../../../examples/ladder/maps.json)中的唯一配对。配对不明时保留未知，避免因为没见到敌军就停造陆军。看到重工、矿场、基地车或建造厂后更新基地位置。推断坐标只能用于规划，不能当作可攻击对象。

陆路相通时，盟军和苏军优先派狗，尤里用新兵。标准战隔海时，科技和生产条件允许后改派飞行兵、武装直升机或飞碟。原版海战模式禁用这些空中单位，首座船厂在建时先派地面侦察员勘查岸边，让完整地基进入本席视野。船厂落地后由驱逐舰、潜艇或雷鸣潜艇沿海探索。实际生产与选址以裁判当步许可为准。

侦察与其他任务共用生产队列，抢占中立建筑等紧急任务可能先行。侦察员发现敌家后转向外围，避开已知火力，继续探查矿区、科技建筑和剩余黑幕。路线受阻时改道或稍后重试。防守严密、地形隔绝或提前结束的对局可能留下盲区。

敌方单位随本席观测进入单位表。失去视野后，旧编号立即失效。诊断日志的 `opponentBase` 记录基地位置与依据，`scout` 记录侦察阶段、下一落点和本席已探索格数。静态地图本身不增加探索计数。`--no-map` 会关闭这套依赖预读的侦察规划。

## 建立对局

更新旧地图缓存时，请重新运行 `prepare_map.py`。它从公开地图提取高程与坡道，并用地图规则判断悬崖背面能否通行。NexGen 按高程和坡道计算可下令的地图边界，用同一边界统计开图进度。旧缓存缺少坡道列表时，边缘格先按高程估算。对局中以本席实际看到的坡道、桥梁和障碍为准。生成的地图也可供 Buro 使用。

`build.sh` 每次打包都会将完整的公开对位表复制到 `data/duel_maps.json`，不会写入本局席位。单独导出源码且缺少公开表时，脚本会提示并生成空表，多出生点地图需要自行侦察。更新旧安装时请重新运行构建脚本。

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
- 测试海战时，在 `prepare_map.py` 命令末尾追加 `XTSUNAMI.MAP`，再把对局参数改为 `--mode yr:navalwar --board XTSUNAMI.MAP --spawns 0 2`，同时更换输出目录。
- 支持 [`identity-v1`](https://github.com/kwadraten/ra-arena/blob/8aea2df05745fe0bba307f61bc855a5ca0df2869/docs/bot-api.md#本席身份与生产实例) 的新版裁判可加 `--identity`，将队列任务交给本席生产记录指明的实际出厂对象。回执缺口、取消或无法确认产物时放弃交接。旧裁判省略此参数。
- 将 `duel.py` 换成 `series.py`，保留 `--root`、`--maps`、`--nexgen`、`--buro`、`--out`，即可在冰天雪地的 0、6 号出生点做十国镜像换边。单局与系列默认沿用[裁判时钟](../../../docs/bot-protocol.md#计时限制和弃权)。本地实验可通过 `--bot-ms` 和 `--bank` 同时调整两席的常规毫秒数与整局储备秒数。复测旧版设置可用 `--bot-ms 600 --bank 20`。
- 系列中的裁判判负保留在战绩里，另写 `forfeit.json` 标明故障和胜者，重演校验数为 0。双方都被判负时没有胜者。平台停顿、整局墙钟中断或无法核对的对局进入 `errors`，不自动重赛。在共享机器上可用 `--jobs 1` 串行复测。
- `./test.sh "$PLAYER" "$MAPS"` 运行协议、策略、科技树、C++ 与 Rust 回归测试。部分上游用例依赖未随仓库发布的 `NX_EVIDENCE` 录像，脚本会报告缺失情况。

## 决策与执行

- **战略**。使用 ModeSelect、DevMode、UnitScore 与 CounterProduction，根据经济、敌方兵种和已有兵力选择建造与反制计划。
- **战役**。根据矿区、地形连通性和战场压力安排展开、扩张、编队和特殊任务。开局地图与对手使用同一份公开输入，静态目标需要重新确认。
- **战术**。使用 Maneuver、Defense、SpecialTasks 和原生战斗估值处理集火、撤离、驻军与渗透。所有动作共用一个输出通道，并跟踪裁判回执和可见状态变化。
