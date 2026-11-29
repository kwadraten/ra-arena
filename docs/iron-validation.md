# Iron：实战验收与复现

开发入口是 `bots/iron/main.lua`，单文件发布物是 `bots/iron-packed.lua`。赛程配置不再用旧版 `bots/iron.lua` 作对照；下文旧成绩里的“经典 Iron”指它，仅作历史记录。

B2 真人局的生产死锁、矿车脱困和一小时陪练赛程见[真人复盘与陪练](iron-human-sparring.md)。下列战绩对应各自的历史版本。

当前双方资源、科技、兵力和侦察的统一分配见[滚动战略账本](iron-strategy.md)。

## 原版 YR：从四油压制转经济、科技

原局 `runs/yr-brutal-vs-iron-dune-01` 是 YR 1.001 的本席视野，不是下文的 VERA 对局。四座油井首次同时归属 Iron 于 f4158，到 f11595 减为三座，f23661 减为两座。实验室 f7207 下单、f8507 出现；幻影 f9474 下单，在 f10052 和 f10340 被手动暂停，f11512 才出现。本席首次看到敌灰熊、光棱分别是 f8424、f11101；Iron 最终没有观察到己方光棱。原局没有结果行，不能据此补写比赛结局。

`examples/iron-native-economy.json` 固定阵营、种子、初始金钱、帧间隔与上限。用任一**新目录**运行（原始录像使用 `spectate`，无界面复测用 `headless`；原版实时桥的采样轨迹不保证完全相同）：

```powershell
dotnet runtime/iron-human-release/RaArena.dll run --engine cncnet --map runtime/little-piece-of-dune.map --mode headless --config examples/iron-native-economy.json --out runs/iron-native-rematch-01 --round 1 --lua-worker aot --trace own
python tools/iron-economy-compare.py runs/yr-brutal-vs-iron-dune-01/trace/round-1/p1-iron.jsonl runs/iron-native-rematch-01/trace/round-1/p1-iron.jsonl
```

第一轮试验 `runs/iron-native-economic-policy-pilot/match`，f20298 正常战败。以双方都有观测的前 20286 帧计算：旧局 / 试验局累计持有油井的帧数为 59445 / 45710（四座各持一帧计四），矿车峰值 6 / 6，已出厂灰熊 7 / 4，幻影 1 / 0；都没落地第二座重工。这次没有重现回灌观测中提早买高科的效果。试验局 f6524 已有两个灰熊，现金 1814，电力余量仅 5。后续调整：当矿线、护卫、流动资金稳定，预留 100 电给实验室，利用原版分期扣款开工；有多油收入又看到成群坦歼时，不因超过某个帧数就把两三辆无支援的灰熊送进对方阵地。

## 比赛条件

- VERA 完整遭遇战，10,000 初始资金、零额外起始单位、无超武。保留原生 Hard AI 的经济及生产规则，不修改地图。所有决策来自本席观测；bot 不读种子、对手名字或地图文件。
- 同组固定种子交换出生位。只把 `finished`、Iron 所在席获胜且（内置 AI 对局）`nativeBrutalVerified: true` 算作击败。到帧上限、弃权、无法确认胜负均独立报告。
- `PCOFDUNE.MAP` 主回归是法国对德国；另测苏军、B2、冰天雪地与同经济的 `pressure`。`plot` 需要在本机安装社区图，未安装时可略去。换边不是独立随机样本。

## 从失败回放学到了什么

旧版 b76 在主图第 22,220 帧被击败。第一次突破 (`runs/iron-field-02`) 不是靠更多矿车：狗先看见敌方生产区，工程师在第 2,140 帧拿到敌兵营，第 2,648 帧拿到建造厂，第 2,873 帧获胜。`verify` 校验全部 2,874 个状态哈希，末态 `cdbb773aa06eb2c8`。这是开发中的首胜，不把同一局的确定性重跑累加进胜率。

新策略让多个工程师分配目标，按距离、建筑价值和同伴的占领任务选择；有油井时也可获得独立于矿车的收入。连续失败会暂缓新一轮突袭。大图加入步兵护送和防空威胁下的配产调整。已展开的基地车不会在展开动画中被移动命令打断。矿场选址按分块矿点和已有卸矿点计算，避免把两片矿区的中点误当矿区。兵力有可打目标时尽量延续射击；后期降低重复决策频率以保留整局指令预算。

## 侦察与科技据点修订（showcase 新版 Arena / AOT）

观战原件为 `runs/showcase-iron-vs-brutal-20261128-232549/`。原始回放逐帧校验末态 `2a65bf43297e909c`，原始 P1 trace 有 6,750 步。地图文件确有 4 座 `CAOILD`、1 座 `CAAIRP`，但旧 Iron 自己的视野只见到其中 3 座油田、没有看到机场，只持有过一座油田。首狗在 f920 出生且当帧获移动令，第二条狗到 f2120 才出生。问题是有效覆盖和后续调度，不是第一条狗在出生格完全没有命令。

当前发布包 SHA-256 `afab4c0b905e1322bec0fc9e301ea81fd19d4fd9a193c5b128655b4d79fd7e19`。用 **`runtime/showcase/bin/RaArena.exe`、`runtime/showcase/iron-vs-brutal.json`、多文件 `bots/iron/`、`--lua-worker aot`** 重测。地图坐标和敌军全图信息均未写入 bot。持有过不等于整局守住，也不计作整局胜利。

| Showcase 实测 | 原出生位，2032017548 | 换边，1841503925 |
| --- | --- | --- |
| 前两犬出生 / 获首次移动令（帧） | 908 / 908；1020 / 1020 | 908 / 908；1020 / 1020 |
| 机场首次看见 / 占领（帧） | 4328 / 5092 | 1940 / 8820 |
| 同时持有峰值 | 4 油田 + 机场（f5092） | 3 油田 + 机场（f8820） |
| 最后一帧观测与结果 | 3 油田 + 机场；f27000 达帧限 | 0 处；f18304 负 |

新版原局在 f4740 看见 `(68,55)` 油田属于对方，f4844 夺回，随后 f5092 五处同时在本方建筑表。统计取自 `runs/iron-objectives-release/trace/`，结果取自同目录的 `results.jsonl`，两局均实际使用 AOT。第一局逐帧回放校验末态 `5ded9a64124731a1`。

借鉴的材料来自本工程 OpenCode 会话 `ses_ddf59e784ffeEmW6MS7F15ecM2`（`devin/swe-2-1`），其中两份研究回报分别是「研究人类 RA2 盟军 PvP 战术」和「研究 RA2 侦察与局势应对」。把社区建议作为待测战术：分路探图 / 短途确认生产区；工程师各自预订一个据点，走到失去视野的位置后重新索取合法目标；双油收入可优先支持首轮坦克；只把新发现的雷达/高科当作短期进攻信号，看到雷达不等于看到坦克歼击车。高价值据点受步兵威胁时才为其布置碉堡。

`examples/iron-vs-brutal.json` 对应的 `dune` 回归（另一种子 **498121141**、不同公共集结点）同包换边两胜，f2645 / f5145，末态 `f2ba12871fc8a797` / `ffaf8cde14015a92`。原始数据在 `runs/iron-objectives-release-validation/dune/`，不能记到 showcase 的战绩上。

同一发布包在 B2 同经济换边对经典 Iron 2–0、对 `pressure` 2–0，六局回归与产物哈希见 `runs/iron-objectives-release-validation/summary.json`。尚无真人对局数据。

```powershell
runtime/showcase/bin/RaArena.exe run --config runtime/showcase/iron-vs-brutal.json --mode headless --lua-worker aot --out runs/iron-objectives-review
python tools/iron-objective-report.py runs/iron-objectives-review/trace/round-1/p1-iron.jsonl
python tools/mock-lua.py bots/iron-packed.lua tools/mock-scenarios/iron-objectives.json --arena-dll runtime/showcase/bin/RaArena.dll
```

另有可入库的 `examples/iron-objectives.json`，将原展示局的第一轮种子固定，用于同种子交换出生位。原 `runtime/showcase/iron-vs-brutal.json` 未指定 `scenarioSeed`，其第二轮种子不同，比较时以各轮 `results.jsonl` 为准。

## 上一发布版战绩（以下成绩属于旧哈希）

最终候选产物大小为 **104,709 字节**，SHA-256 为 `3dd53d98cbbee481df9c9dd34a09328b8aaf4f01327c8c2ed051d2d8dd3bcd3f`。整套使用相同字节的快照。B2 上的同经济回归：经典 Iron 两胜（8,717、10,288 帧，回放均经 `verify` 校验），`pressure` 两胜（14,334、30,523 帧）；同图对苏军冷酷则两负（17,452、15,586 帧）。这几组不能混算成冷酷胜率。暂无真人对局记录。

| VERA 原生冷酷（每组两个出生位） | Iron 胜–负 | 两局结束帧 |
| --- | --- | --- |
| Little Piece of Dune，法国对德国 | 2–0 | 3,410 / 4,174 |
| Little Piece of Dune，苏军对法国 | 2–0 | 2,973 / 3,195 |
| 每人一小块地，法国对德国 | 2–0 | 2,654 / 3,410 |
| B2，法国对苏军 | 0–2 | 17,452 / 15,586 |
| 冰天雪地，法国对美国 | 0–2 | 12,449 / 12,405 |
| XMP02T2，未用于调参的地图/种子组合 | 0–2 | 15,166 / 25,866 |

12 场冷酷均通过 `nativeBrutalVerified`，加上 4 场普通 bot，全数正常结束，无弃权或超时。对冷酷的 6 胜 6 负未达到交接计划的跨图 ≥80% 目标。主图法国两局的回放末态哈希分别为 `449ae19905ecf969`、`9c130bdf944a7511`，均已逐帧校验。原始成绩：`runs/iron-acceptance/summary.json`、`runs/iron-acceptance-holdout/summary.json`。

下一轮优先复盘冰天雪地 0 号位（开局基地车无合法部署，移到边缘后连移动候选也耗尽），以及 B2 首轮工程师失利后，坦克与矿车争用生产线的阶段。尝试过将基地车前移到敌近处：在 B2 仍两负且同经济经典 Iron 从两胜退化为两负，发布版已舍弃这条开局。

## 复现

从仓库根目录运行，需要已 staging 的正版素材、Release 版 VERA 主机及 Arena。输出目录必须不存在。

```powershell
python tools/pack-bot.py bots/iron --out bots/iron-packed.lua
python tools/mock-lua.py bots/iron-packed.lua tools/mock-scenarios/iron-capture.json
python tools/mock-lua.py bots/iron-packed.lua tools/mock-scenarios/iron-deploy.json
dotnet build dotnet/Arena -c Release
python tools/iron-benchmark.py runs/iron-review --cases dune soviet b2 ice pressure holdout
# 有 runtime/maps/YiKuaiDi.yrm 时也可指定 --cases plot
```

工具先固定一个 bot 快照，再按组保存配置、逐局 `results.jsonl`、回放以及 `summary.json`。只看一局用 `examples/iron-vs-brutal.json --round 1`；普通 bot 循环赛用 `examples/iron-sparring.json`。验回放：

```powershell
target/release/ra-arena-vera verify --replay runs/iron-review/dune/replays/round-1.json
```
