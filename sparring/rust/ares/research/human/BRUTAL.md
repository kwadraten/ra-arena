# 沙丘一角对美国冷酷的分阶段试验

只研究 YR 零售普通玩法。未找到同时满足 PCOFDUNE 原图、美国 AI、冷酷、同席与 RA Arena 配置且有可核对动作序列的攻略。[同名图视频](https://www.youtube.com/watch?v=BbCu6J9U3mM)标题是尤里对苏军，仅做图名辨识。以下分开标出玩家经验、规则事实、候选阈值和可运行验证。各网页归作者所有，未获转载许可，不复制正文或录像。

## 首先改变什么

1. **区分侦察、抢点和实际攻势。** 最早看到一个 ENGINEER 或 GGI 不能证明整队来袭。用小组保护机场的接近路径，主力仍留给矿厂与重工。若家里已经遭遇能破防的兵力，取消远送。
2. **队伍接近对方基地后不再做无收益重复接触。** 两次完整接战窗口都没有确认摧毁关键目标、改变归属、让己方兑现更多采矿或削弱下一波威胁时，加入转型分支。窗口按一次重组、到场、交锋、退出划分。连续两个观测帧不构成两次窗口。同一个目标的多次 attack 也不能当作多次伤害。优先检查己方能否对抗敌方 SREF。
3. **尤里优先测试低科技转换。** 有 NAPSIS 与 YAWEAP 时，一辆 LTNK 加两名 INIT 的标价合计 1100。改为一辆 TELE 花 1000，在已有护卫、能保持距离且缺少远程手段时值得比较。没有护卫或目标始终是步兵时继续补前排。第二条路线是满足电力和生存余量后再上 YATECH、DISK。两条均应与原队列对照。
4. **将超时分成困守和濒临失败。** 只剩残余建筑、无法造车且没有建造能力，与保有两矿、重工和建造厂但无法突破的局面分开统计。前者先复盘何时丢主基地，后者比较保留、限额转型与改道。不能把拖至超时视为守住。

上述方向来自对自有 Ares 局面样本的定性核查。未将样本或实战日志放进测试。combat 只作候选线索，produce 只是提交，own 为定期采样。未完整观测的时段不做未生产、未击中或 AI 意图的断言。

## 玩家证据与边界

* **地图直接证据，非 AI 专用。** [CnCNet 原图讨论](https://forums.cncnet.org/topic/7656-opinions-wanted-on-competitive-1v1-yuri-maps/)称抢机场与宝石、通路相互关联，尤其提及盟军对苏军的不对称压力。也有 [XWIS 反例](https://xwis.net/forums/index.php/topic/44502-i-just-realised-how-shit-qm-is-on-ra2/page-3)认为丢掉该区域仍能靠建筑或其他路线挽回。不要将守机场本身当作胜利。
* **冷酷对局经验，地图和人数不同。** [中文 YR 盟军对七家冷酷](https://www.hongjing.cc/yr-allies-versus-456.html)强调防守和资金稳定后让掩护单位伴随光棱推进。[英文冷酷讨论](https://www.reddit.com/r/redalert2/comments/1s03fcn/how_to_beat_brutal_enemy/)提到开局向矿延伸、侦察和开第二矿，以及大量矿车挤同一矿区后耗尽的失败。不能从多家 AI 直接移植固定建筑序列。[启动与经济条件](OPENINGS.md)表明当前旧式内置冷酷可能有额外开局赠款和矿款倍率，不能靠一辆矿车受阻就假定 AI 断资。
* **YR 玩家对战和手册。** [XWIS YR 指南](https://xwis.net/forums/index.php/topic/62084-yr-players-guide/)索引给出先感应器与磁电、后实验室与飞碟等顺序。[尤里讨论](https://www.reddit.com/r/redalert2/comments/1hqdv1p)也谈混编与空中路线。[CNCNZ 单位条目](https://cncnz.com/games/yuris-revenge/yuris-units/)用于辨别能力。[ToE 手册](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/page-3)涉及光棱与武装直升机，偏多人图。仅迁移远程与护卫的分工。
* **载具与蜘蛛。** [兰博工程师](https://www.ra2.com/information/1195543229914689536)、[YR 防空履带车](https://www.gamersky.com/handbook/200803/99737.shtml)和 [RA2 玩家手册](https://xwis.net/forums/index.php/topic/59475-ra2-players-guide/)的可查文字支持用载具运工程师，RA2 的搭配仍需 YR 重新检查。仅使用正常装载、移动、卸载、占领。[兰博蜘蛛](https://ra2.com/information/1240070237655822336)索引支持选择附着时机，但文中苏军镜像经验不能直接外推到会传回矿厂的 CMIN。[Seke 矿车教程](https://xwis.net/forums/index.php/topic/177567-sekes-guide-to-miner-control-and-refinery-placement/)还将超时空回矿列为反制。绕侧路是独立假设，不能当成原文验证。

## 可执行门槛

|ID|触发并申请的资源|退出条件、失败恢复和度量|
|---|---|---|
|B01|机场通路仍可争时，一名探路者确认路线，第一名工程师在机场和同侧井间比先到窗口。对方只有工程师或轻步兵时先试近处小组应对|确认对方已有足够护卫且无法先到，就切身后油井。禁止动用已承诺抢点者追击。比较实际占领、后续可放位置和两次回款|
|B02|脚下矿与重工仍可持续运转，已占机场就看空降列表与落点。敌 PDPLANE 出现时看实际落区，保留一个可及时回矿区的小组|没有授权候选不尝试落伞。飞机飞过不等于已投兵。敌人只佯动时不抽走整队。支点受阻后改用侧井，避免把反复打同一科技建筑计作控图|
|B03|有前排且可通行，见 SREF 或连续两次推进无效，给远程分支留钱。盟军有 GATECH 后试 SREF 配普通车或幻影。苏军先比较现有 NAWEAP、NARADR 下的 V3 与补科技后 SCHP|前排未到、对方持续拦截、已不能及时部署或撤退时换线。记录每轮能否消除实在阻碍。空军要同时核对停机位、返航、对方当前防空和地面护卫，不能照搬机数|
|B04|尤里有 YAWEAP、NAPSIS 和目标合法动作时，优先试 TELE。对车与对建筑是两种效果，前者需观察牵引或位移，后者看建筑实际血量。保护磁电的车辆与其分开排程|缺护卫或对方已逼近则先撤。若只有步兵则改常规。已有足额电力、能承担实验室和飞碟时，分别试对 GAPOWR 的供电压制或 GAREFN 的经济影响，按真实连接状态记账|
|B05|守家比较苏军 NABNKR 配可驻步兵、尤里 NATBNK 配可进入的车、盟军合法展开与掩护。比较留守能争取的援军时间和牺牲机动性的代价|没有可用驻员就不预支输出。对方能在范围外消耗建筑时转机动。失去生产能力时优先保回矿路、可恢复设施和可兑现目标|
|B06|一只未承诺 DRON 生成直线与低暴露绕行两条路径。只有游戏目标可附着、未有同一目标任务、路径可通、可到达时刻早于离场或回传窗口才考虑|目标有拦截护卫、转向、被修复或已回厂时取消。比较同等开销改投车辆护卫的净损失。命令成功不等于附着成功|
|B07|本帧 board 合法、载员和载具同属己方、目标仍暴露时，派一车一工。按装载反馈、接近、可卸位置、卸载、重新解析本帧 ID、capture、归属改变逐项确认|登车失败改步行，卸载受阻换点，敌人回防则带人撤回。卸车后必须重新观察工程师。若目标是己方建筑，用合法 engineer_repair，不能对桥屋伪造该动作|

### 核对游戏配置和 API

原版 TELE 的 MagneticBeam 配置范围 12、MagneShake 为 10，敌 SREF 的 Weapon1=Comet 范围 10。不能按 12 格估算对建筑的距离，也不能把 MagneticBeam 的 Damage 字段当作现金交换值。V3 配置范围 18，SCHP 展开后第二项范围 12。具体行动受路径、层、视野、命中和实际弹种选择限制。NATBNK 为 400、BaseNormal=no，TELE 和 DRON 显式 Bunkerable=no。FV 载位 1、单体 SizeLimit=1，HTK 载位 5、SizeLimit=2。容量只是必要条件。

[协议](../../../../../examples/cpp-sdk/arena.toml)和[主机动作](../../../../../engines/vera/host/src/actions.rs)将 board、unload、capture 与建筑 enter、garrison 分开。超武开关不能代替本席 superweapons 列表检查。NATBNK 可针对己方已入堡车辆走建筑 unload，不能据此推断民房和战斗碉堡可主动卸出。发现敌方防空后要区别仍在工作的设施和失电设施，未确认的供电影响不得算为已失效。

## 验证

从根运行 `python -B sparring/rust/ares/research/human/check_brutal.py`。四项测试通过。[合成模型](check_brutal.py)的两个护卫、两个窗口、严格早于截止时刻均是反例测试阈值，现金为保留最低生存资金后可花部分。离线仅检查筛选与退路，未模拟弹道、队列细节、实际装载身份或建筑受损。

用 [CONTROL](CONTROL.md) 的 VERA20K 测试包、carrier-hills 零售目录和两项 require，指定过滤词如下。8 项中 6 项首轮通过。蜘蛛与坦克碉堡两项首轮因 third_party/vera20k/ini 缺少本机规则夹具失败，另以临时零售 INI 夹具复验均通过。验证的是模拟器内机制，不代表每个接口动作都可发或该开局能赢。

```powershell
& $sim --include-ignored --test-threads 2 retail_magnetron_ retail_drone_fire_frames_survive retail_tank_bunker_entry_with_a_floating_disc a_retail_battle_bunker_admits original_signed_operational_and_drained_generator_assessment retail_siege_chopper_lifts_after_animated
```
