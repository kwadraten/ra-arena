# Iron：跨阵营科技与多功能步兵车

`bots/iron/lib/knowledge.lua` 记录原版乘员的 `IFVMode`、武器射程、运输与生产前置。射程和模式来自 `ini/rulesmd.ini`；对不同兵种的效能和行动收益是策略估值。`bots/iron/tac/gunners.lua` 用当前的生产、登车和攻击候选给组合评分。缴获建筑不会改变 bot 原本的国家，也不意味着所有外国单位都解锁。

例如 FV 的 `Weapon8=CRNuke` 对应伊文的 `IFVMode=7`，不是工程师的维修模式。分散的目标、附近友军、唯一防空车和已有工程师接送任务都会影响选择。未知型号有实际 `board` 候选时可用作运输，但不能凭登车就推断其有伊文或维修武器。

## 可复现实验

```powershell
python tools/pack-bot.py bots/iron --out bots/iron-packed.lua
./tests/Invoke-IronMixedTech.ps1 -Out runs/iron-mixed-repro
```

测试从 `runtime/reference-map.dat` 生成独立地图，加快建造、扩大基地视野并放置可占领的中立苏军建造场。原版兵种前置、IFV 武器和伤害未改。前置脚本负责占领、建造、生产并把乘车双方移出工厂出口；接下来的载员选择、登车和攻击都由打包的 Iron 决定。测试同时检查比赛退出状态、实际发出的动作和后续观察结果，获胜本身不能使测试通过。

当前包 SHA-256：`3d6d44d40afdc03574fcdc8ae47bb4dcf5857a8787f7a9421cfe102a3f50fda3`。在 `runs/iron-mixed-confirmed/match` 的 AOT 记录中：

| 帧 | 观察 |
| ---: | --- |
| 400 | 苏军建造场进入己方建筑列表；随后建成苏军兵营、矿厂、雷达。 |
| 704 | `IVAN` 和 `FV` 同时在场。 |
| 992 | Iron 发出 `board(u15,u10)`。 |
| 1024 | 原伊文离开在场列表，IFV 出现卸载候选；Iron 用它攻击 `e3`。 |
| 1168 → 1184 | IFV 离场；三辆敌坦克 `e3/e7/e8` 从 `100/100/100` 降至 `80/70/75`。 |

`iron-captured-tech.json`、`iron-mixed-ivan.json` 单独检查由 Iron 自主选择生产前置、购买伊文、等待真实登车和取消有误伤风险的进攻。技术链已在受控环境验证，不能据此声称普通比赛会稳定完成整条链。

普通无脚本 AOT 回归 `runs/iron-mixed-confirmed-watch`：用户的《每人一小块地》，种子 `498121141`，第 14730 帧战胜原生冷酷，最后一次观察有七座己方油田。双方都是盟军，这局不是伊文车的实战证据。此前迭代 `runs/iron-cross-final/summary.json` 在沙丘和 B2 对经典 Iron 均失利，不能从这张地图的胜局推出跨图胜率已恢复。

中间快照 `7f9ca82a…` 的十局换位回归见 `runs/iron-mixed-r2/summary.json`：小块地对冷酷 1 胜 1 到帧限；沙丘盟军 1 负 1 到帧限，苏军 2 负；B2 对经典 Iron 2 负，对 `pressure` 1 胜 1 到帧限。合计 2 胜 5 负，3 局到 36000 帧未分胜负；无 bot 故障或弃权。这组结果对应放宽前期工程师预算的试验快照，不是上述最终包的十局成绩。

## 后续版本：侦察接力与工程师决策

当前单文件 `bots/iron-packed.lua` 为 112195 字节，SHA-256 `5ba90e6d59fb0b1e383f946dbb851190346821564c3e1c0dd06144613c78b171`。前一版 `3d6d44d4…` 的完整同种子基线已补测，结果为 2 胜、6 负、2 到帧限（`runs/iron-mixed-confirmed-baseline/summary.json`）。

沙丘回放中曾出现预订油田覆盖当前安全兵营机会；B2 回放中工程师因敌矿车出现或目标别名消失而折返。现在把预订作为评分加成，按射程区分无武器的超时空矿车与有武器的武装采矿车；旧侦察报告只用作移动目的地，占领仍需实时合法候选。工程师推进时一只狗可维持视野，另一只继续探索。预订、步行、撤回、搭乘维修、跨阵营补科技等共 12 个 mock 场景已通过。

- 普通展示种子 `498121141`（`runs/iron-r8-watch`）：16652 帧获胜，末次观察七座油田。这是独立展示，不计入十局换位回归。
- `runs/iron-r8-mixed-control/match`：受控前置后，1024 帧确认登车并攻击，1184 帧车消失且附近三辆敌坦克同时受损。
- `runs/iron-r8-mixed-auto/match`：相同测试地图，Iron **从开局自主决策**。544 帧占有苏军建造场，1568 帧伊文在场，1904 帧发出登车，1952 帧确认伊文离场、第二辆 IFV 带人并攻击，原维修车仍在。到 5500 帧未观察到爆炸伤害，端到端效果检查未通过。用 `./tests/Invoke-IronMixedTech.ps1 -Out runs/<新目录> -Autonomous` 复现。
- 换位赛原始记录：`runs/iron-r8-b2/`、`runs/iron-r8-sand/`、`runs/iron-r8-plot/`。用 `python tools/iron-benchmark.py runs/<新目录> --runner runtime/showcase/bin/RaArena.exe --lua-worker aot --trace none --cases duel pressure dune soviet plot` 重跑；不保存逐步观察时仍保留结果和回放。
- 同一包十局合计 **8 胜 2 负**，无帧限、无弃权；小块地、沙丘盟军、B2 对 pressure 各 2–0，沙丘苏军及 B2 对经典 Iron 各 1–1。六场原生冷酷均 verified。这些是固定种子回归成绩，并非对人或随机地图胜率。
- 独立机场回归 `runs/iron-r8-objectives`：两狗在出生帧出发，f4912 看到机场，f7908 实际同时持有三油一机场；之后失守且输局，未恢复历史四油一机场峰值。小块地展示局和伊文车受控局分别回放校验了 16653、3355 个状态哈希。
