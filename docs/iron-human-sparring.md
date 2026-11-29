# Iron 真人复盘与陪练

直接开下一局 B2：见[真人复测启动命令](iron-human-rematch.md)。换图的新旧版本对照单列在[留出地图复测](iron-human-holdout.md)。

`runs/human-vs-iron-b2-02/` 的本席 trace 显示了两个独立的停摆点：

| 证据 | 修订与检查 |
| --- | --- |
| f6031 现金 1591，同一车道的排矿车胜过恢复 FV。随后从 f6049 到 f16531，矿车一直排在暂停的 9% FV 后面。 | 保存发出的队列操作；按下一次实际的车道、型号和进度决定是否重试。低进度车头连续 1000 帧无进展时，即使现金高于 1100 也可清障；保护矿车及接近完工的车头。回灌旧局 f5933–6149，修订版在 f6065 发出 `resume FV`。回灌测试是决策对照，不是重赛。 |
| 唯一矿车长期停在 `(94,56)`，仍能看到附近有矿，但没有 `harvest` 候选。 | [彩矿和脱困](iron-gem-mining.md)：区分可见彩矿、转场与采卸；长期不动且缺采矿候选时，先用合法移动缩短距离。 |
| 两只狗均在出生当帧获移动令，但大兵整局执行了 305 次 `attack_move` 和 130 次 `move`，没有直接 `attack`。这并不能证明从未自动开火。 | 分路巡逻交给警犬、闲置空车和飞行兵；空袭与矿区被占时抽调能打该目标的单位，慢步兵在本地掩护。 |

**真人战术来源。** [CnCNet 玩家指南（PDF）](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) 有狗探图、空军分路打电、工程车偷家、双蜘蛛偷矿、伊拉克辐射车空隙投放、盟军矿车和二矿的开局顺序。[玩家海战讨论](https://forums.cncnet.org/topic/7441-naval-units-revamp/) 说明海军牵制依赖地图与科技。用这些作为可以试错的战术，不把攻略里的胜算或伤害估计当成引擎事实。

**对照设置。** 陪练使用公开观测、原版生产前置、等起始资金和同种子换位。`tools/iron-benchmark.py` 为 Iron 和各对手保存源码快照、哈希、每局配置和结果。默认每局 `maxGameMinutes: 60`；没有额外的短帧限截断。帧限不是和棋，弃权也不是战术取胜。线上真人复测保留原存档，使用新的输出目录。

```powershell
python tools/pack-bot.py bots/iron --out bots/iron-packed.lua
python tools/mock-lua.py bots/iron-packed.lua tools/mock-scenarios/iron-paused-factory.json
python tools/iron-objective-report.py runs/human-vs-iron-b2-02/trace/round-1/p1-local.jsonl
python tools/iron-sparring-report.py runs/human-vs-iron-b2-02/trace/round-1/p1-local.jsonl --examples 3
python tools/iron-benchmark.py runs/iron-air-and-armor --cases skyraid ore-control --lua-worker aot --trace none
```

保留 `--trace own` 可以复盘局内动作；一小时长局的完整 JSONL 可能很大。对比旧版时传 `--iron <旧版单文件.lua>`，避免在同一组赛事中混用版本。

**海上残局的判定。** 上一局真人 `spawn.ini` 设置 `MCVRedeploy=No`、`ShortGame=Yes`。`sell` 会出售建造厂，不能拿它模拟收车；造船厂、造运输船和获准登船也分别是不同阶段。海图组使用零售《Isle of Oades》的 0／3 号对角位。Iron 记录已发现的船厂位置，看到运输船后只短期记住最后位置。目标走进雾中时派能对海的单位复查、搜岸，只有获得本步合法目标时才下攻击令。用 `iron-naval-lifeboat.json` 和 `iron-naval-search.json` 可以分别检查追击与丢失目标后的行为。

**反偷家。** [玩家工程车攻略](https://planetcnc.gamespy.com/Viewc89a.html?id=39&view=Strategies.Detail)和[盟军多人指南](https://gamefaqs.gamespot.com/pc/914165-command-and-conquer-red-alert-2/faqs/51130)建议掩护工程师接近工厂／建造厂。Iron 看到运输单位逼近关键建筑时先派就近单位守入口；只有视野明确识别工程师、海豹、谭雅或间谍时才升级拦截。看见一辆空车不是有工程师在车内的证据。

**陪练改变了什么。** `runs/human-meta-drone/` 的苏军镜像两局均正常输给双蜘蛛接犀牛。`runs/human-meta-drone-diagnosis/` 的第一局本席观测：f6272 在家门约 22 格第一次看到蜘蛛，Iron 却在已造坦克后排入第 4 辆矿车；f6992 敌犀牛出现时矿车才到 3%；f10496 有 4 辆矿车、0 辆坦克，而本席已经看到 3 辆敌犀牛。修订后，前置蜘蛛或常规坦克出现在基地外围、手里已有收入却缺少主力时，暂缓继续塞矿车，优先坦克；短时保留蜘蛛警报，安排一处矿线火力，警报消失后恢复补矿。苏军不再把防空步兵当成盟军部署 GGI 的地面反装甲替代品。`iron-drone-followup.json` 检查这段切换。

## 首轮完整换位样本

以下按正常结束计胜负，不把不同哈希拼成同一个发布版的总胜率：

| 对手 | Iron 胜–负 | 帧 | 记录 |
| --- | --- | --- | --- |
| 苏军双蜘蛛转犀牛 | 0–2 | 12548 / 18975 | `runs/human-meta-drone/`（据此调整配产） |
| 苏军双蜘蛛转犀牛，配产调整后 | 2–0 | 27013 / 28727 | `runs/human-meta-drone-rematch/`；沿用同一份对手快照（`d69fdd7b…`）、同种子、同一对出生位；Iron `45045237…`。第一局回放的 27014 个状态哈希均通过 `verify`，末态 `d9c17b8ebf728f1b`。 |
| 装甲控矿 | 2–0 | 17322 / 17966 | `runs/human-meta-ore-rematch/`，已排除最初陪练无法加载的两场弃权 |
| 海图逃生（初版） | 2–0 | 12032 / 14496 | `runs/human-meta-coast/`；两边均在 f1808 排船厂，但本席建筑表始终没有船厂，未出运输船或第二辆基地车。这两胜不能验证反海藏。 |
| 海图逃生（先探岸） | 2–0 | 15115 / 14494 | `runs/human-meta-final-tricks/lifeboat/`；两边都建成陆军工厂和维修厂，第一局取消无法落地的船厂而未堵队列，第二局未排船厂。均未运走 MCV。 |
| 夜鹰载工程师偷家 | 2–0 | 13426 / 13476 | `runs/human-meta-final-tricks/backdoor/`；两局均观察到 `SHAD` 与工程师。第一局可见载员变化与卸载相符，第二局有卸载命令但未确认效果；两局均无 `capture` 命令。 |
| 夜鹰偷家（修正卸载后抢占） | 2–0，但被偷家一次 | 见结果文件 | `runs/backdoor-reviewed-r2/`；一局夜鹰在投送过程中损失；另一局 f6352 陪练的本方建筑表中实际出现原属 Iron 的建造厂和电厂。Iron 后来赢了整局，不代表它守住了这次空降。 |
| 相同夜鹰快照，修正近基地拦截 | 2–0，均未丢建筑 | 见结果文件 | `runs/iron-backdoor-watch-v2/`；同种子、同位置，预先在建筑外围设拦截点并让两名合适的射手优先打运输机。第二局有工程师落地但未成功占领，发布包 `82850d9a…` 与参赛包逐字节相同。 |
| 伊拉克辐射车 | 2–0 | 12380 / 14993 | `runs/human-meta-ground/radiation-drop/`；两局都有 `DESO`、`HTK`，仅第一局有对手的 `unload` 指令，未据此声称两局均造成辐射伤害 |
| 尤里磁电牵制 | 2–0 | 17913 / 19345 | `runs/human-meta-magnet/`；两局均在对方单位表观察到 `TELE` |
| 沙丘原生冷酷 | 1–1 | 24984 / 10617 | `runs/human-meta-brutal/`；两局均有原生 Hard 凭证 |
| 飞行兵分路骚扰 | 2–0 | 15549 / 18090 | `runs/human-meta-allied/skyraid/` |
| 打电与侧袭 | 1–1 | 12458 / 43148 | `runs/human-meta-allied/blackout/` |
| 防守转科技攻坚（初版） | 0–1，另 1 场对手弃权 | 31418 / 150016 | `runs/human-meta-allied/siege-pivot/`；后局约 55.6 分钟，陪练耗尽整局指令，不是 Iron 的战术胜利 |
| 攻坚长局（中间快照） | 1 场到时限，1 场对手弃权 | 162000 / 156784 | `runs/human-meta-siege-qa/`；第一局满 60 游戏分钟，两席均无故障，但 Iron 没能结束比赛。第二局由陪练耗尽整局预算，不算战术胜。 |
| 攻坚复赛 | 1 胜，1 场到时限 | 100932 / 162000 | `runs/human-meta-siege-counter/siege-pivot/`；双方均无故障，Iron 在第一局约 37.4 游戏分钟获胜。两局 Iron 的单位表均未出现 `SREF`，不能把胜利归因于新光棱配产规则。 |

**海逃机制的阳性对照：** `tests/lifeboat-coast.json` 使用加快生产、放宽造船厂选址的海岸夹具，对手为空闲脚本。`runs/human-meta-coast-lifeboat-proof4/` 中，f5664 发出一次登船，f5824 备用基地车不再单独可见且登陆艇出现卸载候选；登陆艇随后从 `(79,103)` 移至实际水格 `(57,113)`，保持载员。证明了真实引擎里备用基地车可被运到水上，不能据此声称对真人或 Iron 实战逼和。限帧时双方仍存活，裁判记 `timeout`。

最终海逃脚本 `20c13816…` 对发布包 `82850d9a…` 的普通海图复赛在 `runs/human-meta-sea-release/`。两局与先探岸版本的末态哈希均逐局相同，没有落地船厂或出登陆艇。该轨迹没有进入改过的登船分支，不作为两组独立胜局，也不验证水上追击。
