# 多人箱子与混合科技树

适用 RA Arena 裁判 02864e88294c，VERA20K 的多人规则。这个离线模型只评估成功触发的单箱。它不读对手数据、隐蔽格、随机种子或未来状态。脚本使用标准库、同目录的 INI 读取函数及可选的只读地图解包器。

## 复现

~~~powershell
python -B sparring/rust/ares/research/rules/crate_rewards.py --verify
python -B sparring/rust/ares/research/rules/crate_rewards.py --country YuriCountry --map-mix runtime/yr/multimd.mix --map-name PCOFDUNE.MAP
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_crate_rewards.py
~~~

默认读取 ini/rulesmd.ini。可用 --rules 更换底层，重复 --layer 依次传入实际已启用的配置，最后可选地图。--verify 总是单独使用原版样本。层的选择由调用者根据模式和地图决定。支持原版命名和常规非空键覆盖，限既有注册表、普通非负整数权重、正确拼写的国名与物件 ID，不模拟所有 CRC、异常文本、注册表扩展、单人或扩展版语义。出现不支持的概率表直接报错。

## 判定顺序

证据路径以 third_party/vera20k/src 为根，核心为 sim/crates/pickup.rs 的 select_pickup_outcome、mcv_preempt、multiplayer_eligible_slot 与 pickup_crate，以及 sim/crates/effects.rs 的 choose_unit_crate_type、place_unit_crate、money_crate_amount。

1. 检查存活拾取者、Crate 标记和多人被动席位。同步触发器可能修改持有者或中止。房间箱子开关决定随机补箱，已存在箱子的触发另行判断。步行、履带等在移动接受下一格时可触发，另有悬浮移动、超时空到达、跳跃喷气落地入口，见 movement 下的 track_host、track_fresh、walk_head、mech、hover_process，以及 world 下的 object_turn、jumpjet_cruise。未验证常规飞越可捡，不给巡航航空器计入收益。动画高度 200 与拾取资格无关。
2. 已存字节 0 至 18 按固定槽，19 至 255 才抽权重。rules/powerups.rs 的每个读取层若无 Powerups 节则继承全表，有该节则缺行权重归零，缺省水面标志及数值保留。四项额外升级开启时，原版四个零权重槽分别借用 Firepower 权重。发现箱子但未暴露固定槽时不得从隐藏状态推断内容。
3. Bases 开启、追踪建筑总数为零、可用资金严格大于 1500、首个本国可拥有的 BaseUnit 数量为零时，强制改选 Unit，已固定为 Money 也会改。异系基地车不阻止此分支。原版忽略 FreeMCV，Phobos 才采用该键及 FreeMCV.CreditsThreshold。别为触发它盲目卖光建筑，可能先被判负。
4. 原版车辆总数超过 50 或地表为 Water、Beach 时 Unit 改 Money，包括强制分支。Phobos 可改上限或负值解除。不能训练或满级使 Veteran 转钱，无武器使 Firepower 转钱，不能再升级的对应槽也会转钱。水面另查 over_water。Squad 最后转钱。其他非现金槽保留分类，未给战术增益任意标价。
5. 进入 Unit 分支，强制时优先找本国基地车。尚未选出时若 AI.BuildRefinery 前两种任一在册、General.HarvesterUnit 前两种均不在册，取首个本国可拥有的矿车。原版 NAREFN/GAREFN 与 HARV/CMIN 参与，YAREFN、SMIN 不参与。尤里无兼容矿车会回到随机。有效 UnitCrateType 覆盖上述两者，无需 CrateGoodie 或本国所有权。指定车型不能把普通 Money 强行改成 Unit。
6. 随机时从车辆注册表反复抽取，要求 CrateGoodie。基地车型额外要求 Bases 开且采用玩家规则或强制分支。Brutal VERA 采用玩家规则，普通团队 AI 不同。无 Owner 限制。脚本用等概率独立抽取的条件分布，Phobos 可用 1−重抽率 加权。未复刻有限随机精度、实际序列和十万次尝试上限。空池、对象创建失败都没有免费现金。对象已建但落点失败才转钱，沿用 Unit 数值，原版为 0 至 900。资格阶段转钱会按 Money 支付 2000 至 2900。
7. 范围增益另查 Ground 层三维距离，严格小于 3 格即 768 leptons，边界不算。Speed、Veteran 可惠及敌人。合法落车另查空间，已有引擎测试覆盖中心被占后在高两层的第一圈落车。每个拾取、落车、部署、产线开放事件分别确认。箱子消失可能是他人抢先、到期或视野变化。

## 原版估计

假设陆地、玩家规则、开启基地、无强制或矿车优先、可训练且有武器的普通未强化拾取者、车辆不超限、所有车辆均落地。80 种注册车中 13 种允许随机，包括 AMCV、SMCV、PCV。按原版配置的等概率模型，单箱 Unit 概率为 20/110，任意基地车为 6/143，异系基地车为 4/143。

| 情景 | 每箱直接现金期望 | 每箱车辆 Cost 期望 | 异系基地车 |
|---|---:|---:|---:|
| 常规 | 445.45 | 313.29 | 2.797% |
| 开额外升级 | 326.67 | 229.74 | 2.051% |
| 无武器且不可训练 | 1113.64 | 313.29 | 2.797% |
| 关基地，或普通团队 AI | 445.45 | 243.64 | 0 |
| 美方有矿厂且缺矿车 | 445.45 | 254.55 | 0 |
| 强制本国基地车 | 0 | 3000 | 0 |
| 沙滩 | 890.91 | 0 | 0 |

Cost 代表替代价，不能提前列入现金流。追箱增量可按「先到且成功触发的概率 ×（直接现金期望 + 各车型概率 × 落地概率 × 该车边际效用 + 自军增益 − 敌军增益）− 绕行与误工 − 途中损失」估算。落点失败回款按失败分支另加。异系车的边际效用可按新增科技与扩张点收益扣除投产费用、时延和失守风险，避免与整车替代价重复计入。概率表不能证明追箱总是合算。

## 混合生产线

sim/production/can_build.rs 的 requirement_status、prerequisite_on_map、find_factory 分别限制原国、前置与可用工厂。新车按 DeploysInto 展开，席位国籍不改变。RequiredHouses、ForbiddenHouses 仍针对原国。工厂与产品的 Owner 掩码须相交，制造类目和海陆也须匹配。以普通正向前置、科技等级 10、工厂在线为条件，原版从新基地独立起步可走下表。

| 车 | 基地 | 电力 | 兵营 | 采矿 | 重工 | 常规车辆 |
|---|---|---|---|---|---|---|
| AMCV | GACNST | GAPOWR | GAPILE | GAREFN | GAWEAP | MTNK |
| SMCV | NACNST | NAPOWR | NAHAND | NAREFN | NAWEAP | HTNK |
| PCV | YACNST | YAPOWR | YABRCK | YAREFN | YAWEAP | LTNK |

POWER 与 PROC 是通用组，SMIN 也可满足 PROC。已有两组时可省略新电厂和矿厂的科技前置，仍需核算实际供电。重工要求具体本系兵营和基地。即使有 GAWEAP 与 RADAR，非德国席位仍不满足 TNKD 的国籍限制。模型只核对表中普通前置及指定反例，不处理授予、建造上限、被占用的生产队列、断电、资金、部署碰撞与战时存续。下单最终看本席公开选项。

## 验证范围

- 独立 Python 专项 12/12。读取原版十国 × 三车的 30 条完整与 60 条复用资源路线。另读取 multimd.mix 的 PCOFDUNE、XHAILMARY、TOUROFEGYPT、XMP32S8 四图，分别叠到原始 INI，四图基准概率一致，各 30 条完整路线通过模型判定。未声称 120 场实局已出车。
- 原生预言机位于 third_party/vera20k/tools/spatial_oracle。cash_crate 三行检查现金及其中两行抽签区间，crate_pickup 二十行多人样本按已记录抽签核对后续资格，crate_speed_effect 二十三行核对速度位模式，共 46 行、48 个检查，零不符。最初 random_4 反例揭示 Veteran 资格，现保留该检查。速度只支持样本中平地与特定斜坡中心。未从这些样本估计 MCV 频率。
- 主任务在同版引擎运行 sim::crates::pickup::pickup_tests::，含零售测试 36/36，通过步行与履带拾取、强制、玩家与 AI、Phobos 开关、资格回退、附近放车及现金等专项。日志位于本地 runtime/ares/rules/crate-pickup-native.log。该组同时含合成场景与原生比对，不能当成 36 场对战。未确认实际对局异系车到手、展开或新产线的成功率。
