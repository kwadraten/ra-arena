# 后备地堡、保电和残局

本页限定 RA Arena 的 VERA20K 原版 YR 普通多人规则。玩家经验只用于提出动作，INI 给名义值，本机引擎单测只覆盖注明的路径。没有启动对局或测得胜率变化。

## R01　先建一座，等看清再放

[中文术语“后备地堡”](https://moegirl.uk/index.php?title=%E7%BA%A2%E8%89%B2%E8%AD%A6%E6%88%922%2F%E6%B8%B8%E6%88%8F%E6%9C%AF%E8%AF%AD&variant=zh-sg)明确描述预造待放。[XWIS 2010 玩家讨论](https://xwis.net/forums/index.php/topic/166827-anti-engineer-rush-strategies-ra2/)建议苏军兵营后备炮，盟军发现工程车威胁时保护重工。[联机攻略](https://www.cr173.com/html/15787_1.html)提出车与乘员分开处理，基地和重工后放狗。[接触处设防的讨论](https://www.reddit.com/r/redalert2/comments/u5v7hq/)区分携步兵推进与纯车快攻。这些 RA2 建议未经对局迁移验证。视角遮挡技巧不应当成对手看不到对象的依据。

|配置对象|价格|Adjacent / 最远边格差|低电运行门|用途限制|
|---|---:|---:|---|---|
|GAPILL|500|4 / 5|通过|盟军，需兵营和 GACNST|
|NALASR|500|4 / 5|通过|苏军，需兵营和 NACNST|
|NABNKR|500|2 / 3|通过|苏军驻防建筑，空壳没有对应火力，最多 5 人|
|NATBNK|400|3 / 4|通过|尤里坦克堡垒，单独放下不能替代哨戒炮|
|YAGGUN|1000|4 / 5|低电不能按可用计|尤里，多耗 50 电，需评估放下后余额|

- 仓库根目录下的 ini/rulesmd.ini 这五项均为 BuildCat=Combat、BaseNormal=no。third_party/vera20k/src/sim/production/production_tech.rs 的分类把 Combat 对应到 defense。建筑与防御可并行，但消耗同一笔钱。等候物不提供下一座的建造范围，不能靠连放两座越界延伸。
- production_placement.rs 的 cell_in_build_area_ring 按待建矩形外扩 Adjacent+1，排除矩形内部。对方格的两轴距离取较大值。提供建造范围的有效已有建筑必须有实际地面占格在环里，还要满足归属、盟建设置等判定。5 格斜角通过只表示邻接成立。engines/vera/host/src/actions.rs 的 Kind::Place 要求同型成品、非零原点、can_place 与范围检查。只从当前许可候选挑选，落地后核实类型与位置。无候选不能区分尚未完成和目前无空位，应结合队列。
- production_placement_tests.rs 的等待测试覆盖普通建筑反复发布仍持有，production_queue.rs 的 ready_buildings_for_owner 同时查两个队列。没有验证无限时间、基地车收起、工厂转手后必然保留。未放时按占用防御队列处理，观察到更紧急的防空需求、出口将被占、唯一基地濒死，优先在合法安全位置消费成品。单次提交后等待确认，不连点两个 place。
- power_system.rs 的 is_building_powered 先检查正耗电。NALASR 虽有 Powered=yes，Power=0 通过。production/factory.rs 对在造物使用低电倍率，原版参数为短缺时把供需比限制在 0.5 至 0.8，满电为 1。停电会拖慢建造，不会把已完成成品倒退回施工状态。不能据此断定停电时目标必可射击，还要考虑展开、过墙、目标资格。

## R02　出现威胁才消耗防御队列

合成策略建议按下列优先级执行，阈值需要配对实测。

1. 无其他计数建筑或基地车且最后建筑即将失守，按 R03 提前落下。其次处理已见步行工程师与间谍、暴露的下车点，再处理步兵群和抢占成功后的外置据点。只有车辆接近时，乘员未知，保留狗和成品响应两条可能路径。不能从载具直接断言工程师存在。
2. 有生产许可、有兵营、能负担 500 且不会拖欠采矿和主要生产、没有迫切防空需求才考虑预造一座。先满足合法经济和必要防空。候选评价比较威胁路线上可射击的帧数、受保护入口数和距出口的净空，避开矿车通道及墙后无射线的格子。无立即威胁保留，若急需同队列防空则释放。
3. 取下一决策间隔最多 16 帧，另给施工动画、转向和首发留余量。目标到门剩余时间小于首次可射击时间加 26 帧时，一座满配置机枪堡无法保证处理满血工程师，应并行调狗或合法拦截。首发时间不明就不承诺。只把已观察到的资产仍在、威胁被击退或仍接近分开记账，消失不等于击杀。
4. GAPILL/NALASR 原版射程 5.5、伤害 50、ROF 26、SA。三国工程师 75 无甲，理想两击。FV 200 轻甲需要 8 击，首末发隔 182 帧。HTK 180 重甲需 14–15 击，约 338–364 帧。HTNK 400 重甲需 31–34 击，约 780–858 帧。地堡开火打车不等于及时阻止下人。此处只取名义伤害上下取整，不涵盖趴下、等级、修理、转向、地形、动画和火力转移。[玩家的 YR 转向对照](https://www.youtube.com/watch?v=cjek04bCBg0)提示两者首发行为需分开测。

## R03　极端残局和少车断产

[兰博电竞的坦克操作解析](https://ra2.com/information/980308964988170240)区分运动交战与点建筑的机会成本。[XWIS 玩家指南](https://xwis.net/forums/index.php/topic/59475-ra2-players-guide/)给出抢重工或基地与增厂的常见选择。[红警对战细节](https://ra2.com/information/1238976771438792704)提出控制局面后打兵营配合工程师。[红警08 案例标题](https://www.youtube.com/watch?v=RZgZ1lf_F30)提及拆电厂，只作找录像的线索，没有逐帧核验。未找到能证明少车无条件优先拆重工的可信规则。

engines/vera/host/src/launch.rs 优先读取配置里的 short_game，未指定时取 cfg.full()。普通原版短局按 sim/world/house_defeat.rs、sim/house_tracking.rs 的 game_alive 与计数更新，建筑需排除 Insignificant 或 DontScore，另查 BaseUnit 前三项 AMCV、SMCV、PCV。只有几辆坦克不保活。落地的两种普通机枪堡是可计数建筑，不能以待放图标保证存活。未确认模式、特殊任务和扩展规则都不得套用普通短局结论。

- 己方濒死时，最后一座计数建筑且无基地车，禁止卖掉换钱。提前把成品放到射线外的远端合法格，核实已在地图上，再考虑交易。若无可延伸建筑、空位或生产者，无法保证此方案可行。对手只有一个可见建筑也不能排除隐藏基地车、海边或远端建筑。
- 先以可见血量和现有射界估算能否在援军到达前完成。原版两辆普通犀牛同时首发、打满血无修理目标，电厂 NAPOWR/GAPOWR 与兵营 GAPILE 名义 390 帧，重工 NAWEAP/GAWEAP 520，基地 NACNST 585。三车对应 260、325、390。只有 420 帧暴露窗口的两车不应为了满血重工忽略能完成的目标，另需扣除接近和首发时间。受损重工可能翻转排序。
- 唯一可见重工且敌援车威胁大、能完成时优先断车。已见多厂则估计边际减速。打电厂只有在足以压低供电、解除耗电防御或目标本身更易完成时加权，不能假定敌方真实余额。敌无基地且兵营持续出工程师时提高兵营权重。敌兵回防或受损建筑回升超过伤害时撤销。需要按消融记录接触到退出、目标血量变化、己方损失和后续出车，不能将一次提交算成功。

## R04　断电与家犬补位

sim/power_system.rs 默认按实际生命比例缩放发电，YAPOWR 可给每名吸收乘员加 100，满载 5 人时总计 650。host 公开的普通驻军数不足以推出吸收数。dotnet/Arena/NativeView.cs 对己方血量取最近 5%。blackout.rs 按显示血量减 2.5 个百分点后乘基础出力并截断。NAPOWR 和 YAPOWR 显示 100/50 时保守估计 146/71，GAPOWR 为 195/95，NANRCT 为 1950/950。估计无法涵盖扩展供电规则、换主、强制停机或同格同型瞬间替换。

对连续可见的己方旧厂取上次正出力与保留厂估值的较小值，再加新厂估计并减实际负荷。只调节是否重复扩容，真实余额继续决定其他行动。没有基线、跨度超过 32 帧、全部原厂丢失、过期或恢复就清空。己方近期提交护盾指令只记时间相邻。其他突然零出力标为未知，不能证明间谍。原版两种持续参数均为 1000 帧，时间本身无法区分。

watch.rs 只对当前可见有合法候选的入侵者下达拦截。常备守卫先覆盖可渗透发电厂，超过 3000 帧后允许保留一只家犬。已排队、无训练许可或无经济余量时不重复请求。导航改写后核对最终提交，途中点不算到岗。112 帧没有进展释放，原目标冷却 192 帧，驻点 640 帧重评。门槛属于工程选择，尚未做胜率对照。

### 复现

从仓库根目录运行。脚本只读字面 INI，不展开继承，动态局需用实际合并后的字段。可选末尾依次传入各局目录，每个需含配对的公开 ares.tsv 和 ares.jsonl。输出 direct_frames 是 1、2、3 辆车或单座地堡从首发到末发的理想间隔，未引入引擎的射速随机变化。

```powershell
python -B sparring/rust/ares/research/human/check_reserve.py ini/rulesmd.ini
python -B -m unittest discover -s sparring/rust/ares/research/human -p test_reserve.py
$env:ARES_RULES_INI=(Resolve-Path ini/rulesmd.ini).Path
Set-Location sparring/rust/ares
cargo test --locked --offline -p ares-bot --bin ares-bot -- protect_each blackout:: watch:: --include-ignored
```

本机已有八局公开 ledger 独立复算，11 次突然零出力首帧都有旧厂、无家犬，按每次开始时的供电余量估计为 +7 至 +648。2 次紧随己方护盾指令，其中一次结束被截断。另 9 次持续 992 或 1008 帧。没有识别攻击者，也没有证明扩容全部多余，余量 +7 仍可能需要常规扩容。这里只核对信号，未用旧日志作为运行输入或单测夹具。

本地已有 VERA20K 测试二进制用 --include-ignored --test-threads 1 跑通下列过滤项。没有重新构建引擎。等待、双槽和低电项分别用不同测试条件，不能合并宣称已完整实测一座备用哨戒炮在停电时落地射击。

- a_completed_building_waits_in_its_factory_for_placement、a_second_place_of_one_ready_building_resolves_the_pending_foundation、place_ready_building_requires_base_normal_provider_within_adjacent_range、without_a_building_queue_each_yard_builds_one_structure、low_power_speed_floor_and_overrides、retail_pillbox_target_assignment_observes_wall_geometry。
- power_system::tests::original_signed 两项、unit_power_is_added_after_building_blackout_zeroing、a_spy_sent_into_an_enemy_power_plant_blacks_it_out、a_computer_spy_attacking_a_power_plant_goes_in。
