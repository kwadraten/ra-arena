# 生产时钟、付款和可见风险

[版本边界](NATIVE_AI.md#版本边界)。从 RA Arena 根目录运行。包括此前 [固定曲线](ECONOMY.md) 未使用的手动挂起与其他专项样本。

~~~powershell
python -B sparring/rust/ares/research/rules/production_clock.py
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_production_clock.py
~~~

## 时间与价格分开算

[time_to_build_inputs](../../../../../third_party/vera20k/src/sim/production/factory.rs#L810) 用原始 Cost、BuildSpeed、国家对应分类工时、物件 BuildTimeMultiplier、有效电力、工厂数和墙体系数。保留 economy.duration 的逐项截断。原版 .7、.8 等按单精度读入。满电前基准时间近似为 0.9 × 原始价 × BuildSpeed。用正确次序截断后再应用国家、单位倍率，各步截断。有效供电比不低于 1 时速度为 1，低于 1 时原版取 clamp(供电比,.5,.8)，时间除以速度后截断。每多一厂，前一步时间再乘 .8 然后截断。墙系数最后处理，stock_rate 没有传入此参数，不适合墙。每步周期为 clamp(截断(总时间/54),1,255)，最低工期 54 帧。切勿把折后价或难度页的 BuildTime 直接作为计时器输入。

[House 计数](../../../../../third_party/vera20k/src/sim/house_tracking.rs#L376) 只区分建筑、步兵、陆车、舰船、飞机。建筑和防御分队列但共用建筑计数。不同阵营同属一方的同类生产建筑可叠加计数，船坞不加速陆车。计数不是具体产品解锁资格，生产权限、原主人、存活和出口另判。失去可用生产者时，不应当作正常的一厂。原版玩家每类别一队列，VERA 选项 PerFactoryQueues 对独立生产者使用单厂速度。[旧版冷酷](NATIVE_AI.md)按建筑排队有不同语义。

|原版普通国家物件|满电 1/2/3/4 厂周期|一厂供电 99%/70%/0% 周期|
|---|---|---|
|E1|2/1/1/1|2/3/4|
|E2|1/1/1/1|1/1/2|
|MTNK|12/9/7/6|15/17/24|
|HTNK|13/10/8/6|17/19/27|
|APOC|20/16/13/10|25/29/40|
|GAREFN|23/18/14/11|29/33/46|

单厂 MTNK 无停顿工期 648 帧，双厂 486。平均支付需求从 700/648 升到 700/486 信用点每帧。第三兵营对原版 E1 的工时没有边际收益。资金不足时不能据工期直接估计交付增量。先按每条生产线列出到期步，再合并付款。

## 复算下一步

* [工厂扫描](../../../../../third_party/vera20k/src/sim/production/factory.rs#L1902)按活跃 Factory 对象创建顺序，非建筑年龄、类别次序或产品价格。设进度 p 从 0 开始，剩余债 D。到期先按当前周期重新计时，应付 D // max(1,53−p)。现金足够就付并递增 p，否则不扣不进，下一到期重试。53 步付清，54 步免费完成，完成后还可能等待交付。例子里两类订单同帧应付 10 与 5，钱包仅 10，前者先获款。下一轮若仅有 5，前者停，后者可进。
* [电力重评](../../../../../third_party/vera20k/src/sim/world/sim_house_ownership.rs#L444)在工厂扫描后刷新周期，保留已装计时器。若帧 10 开始的周期 8 尚在计时，期间刷新为 3，仍于 18 扣款，下一笔 21。增加或卖掉一厂也要等待计数与重评，不能在提交动作时重置所有时钟。全局缺电降速与显式关闭最后一家可用生产者不同。后一种可以系统挂起，重新上线可触发恢复。只写新速率不解除暂停。host 的 PowerToggle 需扩展及规则允许，普通原版不能当作随时可下的指令。
* [Resume](../../../../../third_party/vera20k/src/sim/production/factory.rs#L356) 对未完成暂停单先解挂、重开完整周期，再以 D // (54−p) 判断是否可负担。失败返回不一定撤回开钟。合成反例 D=530、p=0、钱包 9，恢复通过而首次付款 10 失败。手动等待时错过的周期不补发。
* [工业工厂](../../../../../ini/rulesmd.ini#L12800) 对 UnitsCostBonus=.75。HTNK 新单价 675，周期仍为 13。旧单 D 不变。[取消](../../../../../third_party/vera20k/src/sim/production/factory_lifecycle.rs#L754)按当时 Cost_Of 减 D 结算，可能出现负值。例如 HTNK 原价 900 首次付 16，获得折扣后取消差额 −209。反向折扣单付 12 后失去折扣取消差额 +237。示例只算该项，不含工业工厂自身售价、生产机会及等待。兵营出售原生 3 例都到退出地图才判留单，两例失去最后一座退回 1 并清队列，另有一座时保留。不能把建筑卖价和订单退款重复计算。

## 新兵等级与验算

[新对象初始化](../../../../../third_party/vera20k/src/sim/world/world_spawn/construction.rs#L544)先看国家列表，再看间谍收益。普通间谍兵营收益要求 Trainable 的步兵，重工收益给 Trainable 的非海军单位及可收起非海军建筑。JUMPJET 属步兵，普通飞机不吃这两项。既有对象或已经生成的在制品不得假定自动受益。一次授予是一星，不能把重复间谍叠作三星。MTNK、HTNK 一星有 STRONGER、FIREPOWER、FASTER，无 ROF。E1、E2、APOC 有 ROF。若只比较连续对射、忽略取整与转向，前者名义生存 × 火力为 1.5×1.1，后者再除 .6。该指标不代表真实战损或可兑现资金。应对预计未来实际初始化的合格对象逐一计边际收益，并扣除获取成本和风险。

原生局部检查共 318 项相符，含 5 条挂起序列、5 条尝试次数、275 次付款、5 个终态、9 组电力刷新及 9 组旧计时器保持、6 个出售时点、4 个恢复内核。未验证任意地图扩展、动态排产、天气及同帧任意现金事件先后。报价 helper 只用于单折扣示例。16 帧观察常无法唯一确定付款相位、队列生成顺序及电力重评，建议同时跑最早和最晚到期，边界内用实际余额修正。固定 curve 只适合固定周期，不能模拟次品出厂延迟、时钟重写和暂停。

旧 sim 的专项筛选与 [CARRIER.md](CARRIER.md) 使用相同双 REQUIRE。日志在 runtime/ares/rules/production-engine-retail.log。

~~~powershell
& $sim --include-ignored 'sim::production::factory::tests::' factory_counters_follow factory_counts_match production_start_price industrial_plant_retail factory_infiltration_makes country_and_spy_starting mixed_land_and_naval explicit_power_toggle_holds offline_backup_lifecycle forced_offline_successor --test-threads=1
~~~

升级前 sim 专项全部 20/20 通过，总耗时 421.80 秒，包含原版工业工厂、同类兵营关闭和恢复、跨海陆分类、国家与间谍产生的一星等。静态路径复核使用 main 02864e88294c3370fb0de7aeb602d8118ed30168。

## 本席进度与现金校准

[host](../../../../../engines/vera/host/src/view.rs#L454) 将 p 投影为 floor(100p/54)，可用 ceil(54×百分比/100) 反推后校验。state=paused 合并了 on_hold 和 suspended，不能仅凭这一行断言手动挂起。ready 可等待放置或出口。queued 数量不含当前在制品，按类型合并，没有可依赖的尾部顺序。设新开工时的报价 C=53a+r，第 p 步剩余债为 n×a+min(n,r)，n=max(53−p,0)。这是每步整除并把余数留给末尾的递推闭式。看不到已装计时器时，固定周期 R、未来 H 帧分别按 floor(H/R) 和 ceil(H/R) 给出无阻塞付款范围。

~~~powershell
python -B sparring/rust/ares/research/rules/queue_view.py runs/ares-main-visible-a runs/ares-market-b runs/ares-skills-a
~~~

仅校验本席开局首次无并发、无回款的电厂。令 t 为申请决策帧，预测采样 f 的步数为 clamp(floor((f−t−1)/R),0,54)。新版 main 02864e882 的 no-shroud 四局共 104 个采样，进度与现金各 104/104。把常数 1 改为 0、2 或 16 时进度各为 86、98、0 个相符。两批旧裁判分别各 208/208，三个对照各 172、196、0。这不能鉴别所有子帧事件顺序，也不外推到重复下单、电力重评帧或多线付款期间。


## Ares 生产模块和复验

[production.rs](../../crates/cli/src/production.rs) 的输入只用当前视野、公开规则和本席历次状态。新申请按本次实际提交记录，不保存跨步 actionId。未应答等 32 帧后释放。开工用同槽同型号队首确认。临时停顿保留已锁单价。交付候选至少需要此前出现订单、两次观测间隔 ≤32 帧、上次进度足以完成、队列离开且同型持有量净增。一个新 Actor 能唯一对应时才交给首拍任务统计。失去队列、跳过观测、赠兵、俘获及同型同步阵亡会导致过期、误配或漏记。超时和过期允许重新申请。交付候选、下达任务和任务完成分开计。

[时钟](../../crates/cli/src/production/clock.rs) 用公开 buildFrames 作为基础时长。没有该字段时按未打折成本计算，再依次应用物件系数、电力、同类生产者和阶段量化。暂以普通国家、非墙、普通共享队列为限。公开 price 来源是 obj.cost，工业折扣另算。此近似使用常规浮点、千分率和有界循环，不能替代 x87 极端输入或扩展规则。若缺少生产者或基础数据，周期记 0，预留按全部剩余费用。缺报价时沿用现有 Book 的粗略值，不能据此确认可支付。低电期间另以本席正发电建筑的铭牌之和、其它 ≥80% 的在建电厂恢复后的快周期做压力预算，实测周期仍按当前发电量估计。尚未精确模拟恢复时刻和剩余装钟，可能提前多留。暂停单也保留恢复后的支付空间。尾部按每种都可能紧随该队首分别预留，可能高估。

预测回款取最近至多 64 拍，至少 256 帧和两次正残差，余额变动加可确认的同订单付款，单拍截到 0–2000，按时间平均折半。漏记首尾支付、出售、占领和修理均会污染残差。缺口取未来 1、16、32、64、128、256、512、1024 帧内各适用节点及终点的最大值，未覆盖两点间的瞬间短缺。增设工厂和工业折扣的估值只对已有产线、给定单品持续需求有效。扣除队列等待、建设和上电时间后，分别按工期与可用现金限制产量。按新增件数的原替换成本加共同订单节约额减建筑价格计分，不保证销量、战果或其他队列不受影响。

在 sparring/rust/ares 下运行，默认不读取原版资产。忽略测试需本机规则和 Ares 本席 TSV。

~~~powershell
$env:ARES_RULES=(Resolve-Path ../../../ini/rulesmd.ini).Path
$env:ARES_RUNS=(Resolve-Path ../../../runs/ares-main-visible-a).Path
cargo test -p ares-bot --bin ares-bot production::tests --locked --offline -- --include-ignored --nocapture
python -B research/rules/check_forecast.py ../../../runs/ares-forecast-a
~~~

11 项 Rust 检查通过。含 12 项原版工时和 4 局电厂重放，104 条余额全部吻合。未来 16、64、192、384 帧仍在同一条订单的 272 个窗口，预留均覆盖实际支出，162 个正好相等，其余至多多留 16。

另对 main 上 8 局修正前的诊断做留存核对。10,244 次观测，552 笔申请，551 笔出现同型队首，499 次交付候选都有对应型号净增，199 次首拍分配，49 次过期或未确认，4 次未结。这是状态一致性核对，非独立身份标签。10,052 个 384 帧滚动窗口的未来余额平均绝对误差 561.5，包含后续新增订单。只取无新增申请、无过期且期初有预计支出，3,031 个窗口中 855 个与推断的债务减少量相等，13 个低估，其余高估。后者常含低余额停工。债务减少量是用公开进度反推，不能冒充引擎付款流水。剔除起始余额低于 20 或已停顿，出现缺口预警的 1,201 个窗口中 910 个后续余额跌破 20，未预警的 6,698 个中也有 742 个跌破。相邻窗口高度重叠。

13 个低估窗口集中在三局的发电恢复。例 0001 帧 11328 预计 297，NANRCT 进度显示 384 帧内扣款约 392。另两局涉及待完工 GAPOWR 和在制 SREF。已加入上述恢复情景，两条合成回归均先复现低估再通过。八局数据只作修正前对照。


补充独立校验。对修正后的 runs/ares-calibrate-a 运行 check_forecast.py，4 局共 5864 次观测，285 笔申请全部看到开工，262 个净增候选、92 个首拍获令、21 个未确认。1766 个固定申请且期初有预计支付的窗口中没有低估，317 项与进度推断相同，其余均多留。5768 个完整 384 帧窗口的余额平均绝对误差约 519.25。不同批次的游戏过程和决策都有变化，不能据此归因。
