# iron 通用化升级计划与进度

目标：iron 成为适配所有国家的通用 AI、arena 默认最强陪练。稳定击败原版冷酷 AI（不作弊），并在各种地图与非经济作弊的强 AI 持平。

## 事实底盘（调查结论）

### 引擎（vera20k sim，全部为完整实现）
- 科技树前置完整：Prerequisite/TechLevel/Owner/BuildLimit/特殊组；建筑被毁/出售/断电触发事件驱动重算，失效在制品取消退款
- 低电 = 生产减速 + 雷达失效 + Powered 防御瘫痪 + 断电工厂无效
- 碾压：任何移动进格即触发，无需专门指令；Crushable=no（军犬）免疫
- 占领/间谍/IFV 换武器/运输/维修厂/修理 IFV/弹头克制全部实现
- 手动下令攻击无效目标仍会开火（忠实原版）→ bot 必须自己避免

### 后端差异
- CnCNet 桥 v4：capture/sell/repair/board/unload/repair_vehicle/harvest/force_attack 全部端到端可用
- VERA v5：仅 move/attack_move/attack/deploy/produce/cancel/place；其余由 P5/P5b 补全中（独立 agent）
- 观测限制：乘员不可见；敌方生产/电力不可见；IFV 仅暴露 repair 模式位；敌血 5% 粒度；失联别名重分配

### 对手分析
- 冷酷 AI = 作弊经济（+100% 矿收入、多矿场）+ 写死脚本 + 贪心目标；无集火/撤退/适应；经济可绞杀；命门是产能建筑
- 超级 AI = 脚本密度+并行生产拉满；对它经济绞杀失效，必须靠交换比优势与 timing 打产能
- iron 历史败因：低科技快攻无法终结比赛；无高科转型/防空/反重甲；遇 APOC/V3/DESO 崩盘

## 架构（多文件 bot，docs/multifile-bot-draft.md 规范）

```
bots/iron/
  main.lua          入口：单命令仲裁（内部列表化，为 P5b 多命令预留）
  lib/util.lua      几何/打分/可复现 PRNG
  lib/knowledge.lua 静态知识表（三阵营全单位/建筑：角色、克制、射程、杀伤价值）
  lib/state.lua     快照折叠 + 跨帧记忆（敌建筑坐标簿、波次、国家识别）
  lib/ops.lua       对手建模（剥夺打分、断电权衡、进攻窗口、威胁画像）
  lib/squad.lua     squad 层（战力估算、打/撤、成团阈值、集火分配、凝聚）
  lib/macro.lua     经济生产（阶段储蓄预算、科技转型、双工厂、威胁配产）
  tac/init.lua      角色化单位战术（克制打分、碾压引导、炮兵/维修/工程师）
```

打包：`python tools/pack-bot.py bots/iron --out bots/iron-packed.lua`
迭代：`pwsh tools/iter-iron.ps1 -Config examples/iron-quick.json -Out runs/xxx`（串行打包+对局+指标输出）
批量：`python tools/arena-matrix.py --config X --runs N --out-root runs/matrix-N`

## 里程碑

| 里程碑 | 标准 | 状态 |
| --- | --- | --- |
| M0 架构迁移 | 多文件骨架 + 打包 + 对局不弃权 | ✅ 完成 |
| M1 科技转型 | 对局中出现雷达/维修厂/高科，不再停留五件套 | 🔄 迭代中（储蓄预算模型已修） |
| M2 交换比为正 | 对 arena 弱 bots（economy/pressure/rush）稳定获胜 | ⬜ |
| M3 稳胜冷酷 | lua-brutal 类配置 winner:p1 且 nativeBrutalVerified，胜率 ≥80% | ⬜ |
| M4 全国家 | 10 国可开局作战不卡死（尤里可降级验收） | ⬜ |
| M5 持平强 AI | 与非作弊强化 AI 多图五五开 | ⬜ |

## 已修复的问题

1. 科技死锁（m1/m2 冒烟）：雷达需 1060 但坦克/防空车把现金吃到 520–600 下限 → 阶段储蓄预算，军事单位只能在储蓄目标之上花钱
2. squadFlee 级联：远方敌人瘫痪全军 → 仅 <6 格近距触发；防御 stance 死战
3. 敌步兵战力高估（0.4）导致优势局也逃 → 0.15
4. attack 打分结构：距离惩罚过重压过交战 → 降距惩罚+在射程内加成
5. CPU 超预算弃权（q4）：squad shouldFight 每单位嵌套扫描 → 每 squad 每步缓存一次；战术层全面平方距离
6. VERA host 配置 bug：`nativeAiSide: null` 污染配置导致所有 VERA 对局 invalid → Arena 序列化 omit-null
7. 知识表零售校验（extract-ini + tools/ini-roster.py）：修正 SNIPE/BEAG/YTNK/ATESLA/NASAM/NAPSIS/PCV/NATBNK 等 ID；SMIN 1750、TTNK 1200、MGTK range 7、HARV armed range 5.5、GGI 行走态可碾压、DISK speed 15 等数值
8. 矿工 harvest：VERA 已开放 harvest 候选（economy bot 在用）→ main.lua 低优先级兜底发车
9. `"wait"` 字符串误用：decide() 无指令应返回 nil（字符串 "wait" 是平台慢决策容错路径，显式返回会被判 invalid）
10. harvest 重发中断往返（replay 取证：矿工原地振荡零收入，1721 帧生产真空）→ 静止检测+120 帧门槛
11. 矿石情报黑洞：`api.terrain()` 只含可见格，矿脉（14.56 格）从未入视野 → 利用 harvest 候选坐标做矿石情报源
12. firstWave 死锁：现役坦克≥2 在血战前线永远不成立 → 峰值坦克量+产出订单兜底
13. 坦克对步兵 vs.inf=0 错误（AP 弹头对步兵 25% 伤害）→ 全部战斗坦克改 1，不再完全无视步兵海
14. 单矿工经济死局：一个矿车养不起连续生产 → 第二矿车提前到首波后立刻出，且豁免储蓄门控
15. **科技转型死锁根因（已修复）**：`AMRADR` RequiredHouses=Americans / `GAAIRC` ForbiddenHouses=Americans——测试配置 side=0 恰好是美国，GAAIRC 永远不会出现在 produce 候选里，而阵营模板写死 `radar="GAAIRC"`。修复：lib.state 从候选流记忆实际提供的雷达类型（`mem.radarOffered`），macro 用 setmetatable 代理替换。教训：mock harness 手工喂候选会导致保真性失真——mock 全绿而真局全死。取证工具：`RA_ARENA_BOTTRACE_DIR`（Arena 观察落盘钩子）+ `tools/trace-analyze.py`

## 工具链（本轮建成）

- `tools/mock-lua.py`：直接驱动 worker 协议（RALUA001 payload）秒级单测 bot 决策；场景库在 `tools/mock-scenarios/`
- `tools/iter-iron.ps1`：串行打包+对局+关键指标输出
- `tools/arena-matrix.py`：批量矩阵评测
- `tools/ini-roster.py`：零售 rulesmd.ini 对照知识表校验
- `ini/rulesmd.ini`：零售规则数据已提取（extract-ini）
- `RA_ARENA_BOTTRACE_DIR`（Arena 调试钩子）：设置后每个观察 JSON 落盘为文件，可离线重放真实候选流。**注意教训**：不要试图用 Python 代理进程嵌套派生 LuaWorker——worker 的 Job Object 有 `ActiveProcessLimit = 1`，嵌套 spawn 必然 ERROR_NOT_ENOUGH_QUOTA（1816），且这是平台安全设计，不应为调试削弱它

## 里程碑进展

- **M2 科技转型 ✅（2026-11-28）**：AMRADR/GADEPT/GATECH 全链在真对局建成，SREF 光棱出场（r9）。经济修复（双矿车+矿石情报+harvest 静止检测）同时验证：step400 现金 3119。
- 剩余症状：move/attack_move 振荡仍高（550/403），进攻效率待评估；双方 timeout 平局。

## 待办（按优先级）

- [ ] 科技转型验证（雷达/维修厂/高科出现在对局中）
- [ ] 击杀效率（attack 次数占比仍过低；追击 vs 交战结构）
- [ ] 反步兵克制链：FV/狗/GGI 对步兵海的实际效果验证
- [ ] 轮换维修状态机（迟滞阈值）；维修厂上架后的免费维修利用
- [ ] 偷建筑三件套（capture→留用/sell、护送）
- [ ] 骚扰小队模块
- [ ] 防空预警（基洛夫/飞碟/飞行兵）
- [ ] 尤里阵营全套（奴隶矿场经济、心控防御、飞碟海）
- [ ] CnCNet 后端适配验证（capture/sell/board/repair_vehicle 候选驱动）
- [ ] 超武（远期，规则开启时）

## 开放问题

- 维修厂时机：首批坦克出击后补（当前实现），拖慢快攻约 30–40 秒换免费修车+MCV 解锁
- Lua 单文件 128 KiB 上限：当前 65 KB，预计全功能 100–130 KB，必要时知识表压缩编码
- VERA 矿工自动采矿行为依赖原生 idle-mode；无法主动 harvest（协议未开放）
