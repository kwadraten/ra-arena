# korea-storm

RA Arena 第二赛季 C++20 机器人。声明国家：**韩国（Alliance，side 1）**。

## 设计要点

- **模式自适应**：通过 `match-info-v1`（`ra_arena::MatchCache`）读取 `mode.id`
  （`battle` / `meatgrind` / `navalwar` / `megawealth`），为四种模式各准备一套
  建造序列与兵种配比；所有生产指令只从当步 `produce` 候选中挑选，因此规则层
  （TechLevel=11 禁用、前置改写）变化时不会排到不可建的类型。
- **经济**：标准三模式建矿场并保持 4 台矿车（`CMIN`）；巨富模式不建矿场
  （被禁），改用工程师占领油井（地图名匹配时使用公开的油井坐标表，
  否则用可见的 `neutralBuildings`）。
- **建造链**：电厂 → 兵营 → 矿场 → 战车工厂 → 第二矿场 → 雷达（`GAAIRC`，
  兼作 Black Eagle 生产线）→ 第二工厂 → 作战实验室 → 防空/碉堡。缺电时
  强制补电厂；非核心建筑要求留出部队预算（reserve），避免建筑挤占军费。
- **生产**：按"权重 / (1+已有数量)"挑选最缺的型号，各生产线保持 2~3 件队列
  深度；步兵线要求更高余额并且数量封顶，防止便宜步兵饿死战车线。
- **行军与寻路**：自建 512×512 地形记忆（可通行位掩码 → 地面/水域/空中三类，
  采样到但完全不可通行的格子记为阻塞），每步对战略目标做一次 BFS 距离场，
  部队沿距离场前进并只对**当前可见且本兵种可通行**的格子下 `attack_march`
  / `march`。这解决了"往黑幕里下 march 被引擎 `not_admitted`"的问题。
- **目标选择**：优先记忆中的敌方建筑（电厂 > 建造厂 > 工厂 > 雷达 > 其他），
  攻击候选按结构价值 + 距离打分（跳过围墙）；没有任何敌方情报时向
  "地图已知范围内最远的未探索区块"推进，天然适配 1v1 的对角出生点。
- **交战与防守**：基地 22 格内出现敌人即全员回防；进攻时保留离基地最近的
  4 个单位守家；被拒绝的移动指令会把目标格加入黑名单，停滞看门狗在长时间
  无法抵达时换目标。全部状态在进程内（每局独立沙箱，无文件读写）。
- **其他**：受损建筑自动 `repair`；工程师占领油井；空闲矿车重新 `harvest`；
  就绪但引擎长期给不出 `place` 候选的建筑（例如内陆放不下船厂）会被
  `cancel`，避免卡住建筑队列。

## 已知弱点

- 巨富模式预算有限，开局 10000 信用用完后仅靠油井收入，兵力规模偏小。
- 海战模式在没有水域的出生点附近无法放置船厂，退化为陆空打法
  （FV / GGI / Black Eagle）；有水域时会走船厂 + 驱逐舰/宙斯盾。
- 未实现超级武器与两栖运输。

## 本地自测

```bash
python3 tools/build-cpp-bot.py --bot bots/korea-storm --out runtime/cpp-bots/korea-storm
python3 scrimmage.py battle native-medium --bot runtime/cpp-bots/korea-storm --side 1 \
        --waypoints 0 6 --out runs/k1
python3 tools/matrix.py runtime/cpp-bots/korea-storm 108000 native-medium
```
