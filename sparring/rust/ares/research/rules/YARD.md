# 分矿、拉中和出售基地的经济边界

本工具仅使用原版 YR 规则和 RA Arena 仓库引擎证据。运行目录为仓库根，输入每文件最多 8 MiB。使用本机授权规则与原生参考样本，合成单测无需原版文件。

~~~powershell
python -B sparring/rust/ares/research/rules/yard.py ini/rulesmd.ini third_party/vera20k/tools/spatial_oracle/building_sale.json > runtime/ares/rules/yard.json
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_yard.py -v
~~~

## 收车、重展、分矿

[收起许可](../../../../../third_party/vera20k/src/sim/world/world_spawn.rs#L4725)要求建筑不在建造或拆除、UndeploysInto 能解析。基地还需席位授权、对局允许 mcv_redeploy、未被心灵控制。RA Arena 的 undeploy 需要协议支持且通过当前合法性检查，不能仅凭规则默认 MCVRedeploys=yes 推断。[实际转换](../../../../../third_party/vera20k/src/sim/production/production_sell.rs#L819)还依赖多人局策略、ArchiveTarget 或显式收起指令。转换与普通出售互斥，收车不能同时记退款和赠兵。

[宿主展车](../../../../../engines/vera/host/src/actions.rs#L826)排除当前和队列中已有 Unload，检查 can_deploy_slash_unload、地图位置和移除自身占位后的建筑落点。原版锚点为 (x−1,y−1)。[引擎部署](../../../../../third_party/vera20k/src/sim/mcv_deploy.rs#L268)还有转向、场地和延迟检查，底层候补落点逻辑不能代替上游合法性。按事件确认旧建筑消失、己方对应车出现、到位、重展、建筑就绪。途中被打断或位置被占要重算，禁止在旧建筑已消失时凭旧 ID 继续施工。

三家 AMCV、SMCV、PCV 标价 3000，Speed=4。[速度模型](MOBILITY.md)理想满速步进 10 内距/帧，直线 10 格为 256 帧，半速为 512 帧。SMIN 的 Speed=3，理想步进 7，10 格为 366 帧。地图距离须换成可走路径长度，不能用直线估算绕路和拥堵。

* 从现有基地拉中或移往分矿，串行恢复时刻为收车延迟 + 路程帧数 + 部署延迟 + 建筑就绪延迟。首笔新增资金再加未完成的矿厂生产、落位、采集和回款时间。平行建设用其实际完成时刻取最大值。搬迁期间其他产线的损失要依现场队列估计。
* 另造 MCV 不必停止原基地扩张，但增加 3000 的原始价格和车辆生产占用。若已有其他合法建设支点，可省去搬迁。GA/NA 矿厂价格 2000、Power=−50，FreeUnit 为 CMIN/HARV，不能把新矿车再扣一次购买价。YAREFN 价格 1750、Power=0、BaseNormal=no、Unsellable=yes，可转为 SMIN。SMIN 可经 YAWEAP 生产，不能把这一条当普通矿厂提供扩建范围。
* 离散增量余额 Δ(H)=新增结算次数 × 每次新增净收入 − 投资 − 相对原路线损失。首笔到账前次数为零，之后为 1+floor((H−首笔)/周期)。旧矿车改道只计相对原路线增加的收入，不能重复计入旧款。有限矿量、矿车排队、控制权和低电力都会改变输入。
* 合成反例取收车 30、展车 30、就绪 50、生产 200、首趟 150 帧，10 格满速首笔为 716。若投资 2000、机会成本 250、每 150 帧多收 500，则第 1315 帧仍少 250，第 1316 帧多 250。相同窗口改成半速则少 750。这是模型算例，未实测该地图的活动时长和矿量。

## 出售与恢复代价

[退款](../../../../../third_party/vera20k/src/sim/production/production_sell.rs#L112)优先 Soylent 非零值乘国家倍率，不再乘退款比例和工业设施倍率。否则先截断实际计价，再按玩家规则乘 RefundPercent 并截断。一般电脑取全价，模式 0 的 player_control 特例走玩家规则。工具按整数百分比计算，在验证样本的倍率 1、比例 50% 下精确。其他倍率的浮点截断边界未验证。GAREFN、NAREFN 都有 Soylent=300，普通倍率下出售仅返 300。

| 正常自建且未被占领 | 无折扣玩家退款 | 赠兵尝试数 | 普通成员 | 重造 MCV 所需直接前置 | 明列该基地为前置的段数 |
|---|---|---|---|---|---|
| GACNST | 1500 | 3 | E1 | GAWEAP、GADEPT | 19 |
| NACNST | 1500 | 5 | E2 | NAWEAP、NADEPT | 16 |
| YACNST | 1500 | 2 | INIT | YAWEAP、YAGRND | 15 |

[赠兵次数](../../../../../third_party/vera20k/src/sim/crew_survival.rs#L355)在有乘员、允许生还且阵营有效时为 clamp(退款整除阵营除数,1,5)，除数 500、250、750，曾被占领翻倍。[工程师抽取](../../../../../third_party/vera20k/src/sim/crew_survival.rs#L329)在未被占领的建筑厂每次取 0..99 小于 25，最多选一个工程师，再抽会重选。采用全局 Engineer 设置，不能默认赠送本国工程师。实际放置失败会减少人数。赠兵不等于现金。[出售阶段](../../../../../third_party/vera20k/src/sim/production/production_sell.rs#L1156)先尝试乘员离开，最终阶段才向回调后的所有者结算。已有升级的建筑可能只退一个升级。不要在点击或阶段一预支现金。

[生产前置](../../../../../third_party/vera20k/src/sim/production/can_build.rs#L234)对正常玩家要求各项同时满足，组内任选其一，PROC 可用 PrerequisiteProcAlternate=SMIN。卖掉唯一基地后，三阵营的新矿厂、车厂、科技中心等直接前置失效。已有车厂与配套建筑仍可能造车恢复。若未先建相应维修厂或回收厂，它们本身也要求基地，单靠退款无法恢复。既有单位生产是否可继续需检查实际工厂、科技、国家、资源和已经排队的状态。工具只算普通直接前置，不判断队列自动取消、升级、覆盖许可或联机敌我状态。

[短局存活门](../../../../../third_party/vera20k/src/sim/house_tracking.rs#L1141)读取引擎跟踪的建筑数或前三种 BaseUnit 数。其他单位和赠兵无法替代。长局还计活跃步兵、车辆、飞机和指定特殊矿厂计数。不是所有可见建筑都计入跟踪，尤其不能假定尤里可移动矿厂能保住短局。最终判负还经过 [席位与胜负逻辑](../../../../../third_party/vera20k/src/sim/world/house_defeat.rs#L686)。实际策略应在出售前验证保底建筑或 MCV、重造前置和兑现窗口。若能直接结束比赛可单独评价，无法从 1500 固定退款推出梭哈一定优于保留产能。

## 证据强度

独立复验 building_sale.json 退款 34/34、创建尝试 26/26，一项也没有按结果剔除。创建次数比较原生 construct 事件，未预测随机兵种和最终存活。使用 [CARRIER.md](CARRIER.md) 的同一测试程序和资源，40/40 通过，含原生收展流程、赠兵、退款和判负测试。日志在本机 runtime/ares/rules/yard-engine.log。没有测量选手局中实际移动和售卖时长，没有完成分矿或梭哈胜率对照。

~~~powershell
& $sim --include-ignored 'sim::world::building_sale_oracle_tests::' 'sim::building_construction::tests::sales_match_' 'sim::building_construction::tests::undeploy_sales_' 'sim::mcv_deploy::tests::' 'sim::world::house_defeat::tests::' 'sim::crew_survival::tests::' --test-threads=1
~~~
