# 断资、取消、出售和满载矿车的恢复

在这组 RA Arena 公开席位实验中，盟军只剩 0 现金，最后一座矿厂已消失，旧矿车装着 20 斗。高科已付 1316。**只取消高科仍差 684 才能建成矿厂**。出售一座多余重工补足缺口后，矿厂建成，余额 316。旧矿车不会保证自动回厂。按实际进厂条件下令，在本例中将首次回款提前了 704 帧。

## 如何辨认断流

- [host 生产观测](../../../../../engines/vera/host/src/view.rs#L455)把进度 p 截为 floor(100p/54)，完成单报 100。对合法百分数反算 p=ceil(54×百分数/100)。ready 优先，其余 on_hold 或 suspended 都显示 paused。普通单进度 98 已付清，但仍差最后一步。
- [host 的准入](../../../../../engines/vera/host/src/actions.rs#L876)同时校验类别和型号。手动暂停才可 resume，断资停顿或正常运行可 hold。系统挂起、完成等不能直接套用。观察不到候选时也可能是数量限制，不能强行补请求。相同建筑类别的手动暂停单仍占用槽，不能继续生产矿厂。
- [工厂支付](../../../../../third_party/vera20k/src/sim/production/factory.rs#L425)令 D 为下单价扣去已付额，正常到期扣 D 整除 max(1,53−p)。现金刚好够可付，少 1 就不扣且不进。扣款失败置 on_hold，仍按周期重试。若 p=53，D 已为 0。正常、低电和多厂周期见 [生产时钟](PRODUCTION.md)。多线同时付款必须保留其他更先发生的到期费用。实际多厂增产重评有延迟。
- [手动恢复](../../../../../third_party/vera20k/src/sim/production/factory.rs#L356)先解挂、重启一个周期，再比较当前钱与 D 整除 (54−p)。因此恢复后仍可因余额不足显示 paused，候选却从 resume 换回 hold。可在下一次收入后自动推进。仅凭状态字符串重复 resume 会出错。
- [取消匹配](../../../../../third_party/vera20k/src/sim/production/factory.rs#L2028)中常规同型车辆先移除一件未付款的排队副本，活动单继续扣钱。本席 cancel 每次一个。建筑队列扩展和不同 BuildCat 另有分支。活动单[结算](../../../../../third_party/vera20k/src/sim/production/factory_lifecycle.rs#L718)是取消时实际 Cost_Of 减 D。价不变就退已付，取消 ready 可退全款。切换工业工厂等折扣会有偏差，旧价 900 的犀牛第一笔后欠 884，新价 675，差额为 −209，不能假设退款非负。反向情形可为 +237。
- [出售](../../../../../third_party/vera20k/src/sim/production/production_sell.rs#L128)原版玩家普通建筑按规则成本与当前系数截断后再乘 RefundPercent，非零 Soylent 分支直接乘国家系数。GAREFN 退 300，GAWEAP 退 1000，固定现金无残血比例。以出售逆播后资产消失和金额变动确认，当前进入或排队 Selling 即可能不再支持交付。出售最后一厂还可能丢掉前置并自动取消订单，禁止再叠加同一订单手动退款。占领、升级、收车与中途死亡见 [出售细则](CAPTURE_SALE.md)。

预算用三个分支保留时序。当前净余 = 可用余额 − 不可避的其他到期额 − 矿厂尚欠额。取消分支再加匹配活动单的净退款；出售分支再加可行的净售价。新开矿厂按完整报价，已有矿厂单用剩余 D。售厂与取消结算前保留当前分支，不能先把未卸矿计入余额。若已有足够钱，避免出售。如果本金缺口仍无法填平，还应比较其他可行收入、保障供电与后续可生产性。是否值得牺牲最后一家重工取决于可重建性和当前生存风险。

## 可复现实验

基线 02864e88294c3370fb0de7aeb602d8118ed30168，使用与 [清障试验](CLEARANCE.md) 相同的 judge-fire 两文件。地图为本机 PCOFDUNE.MAP 的干预副本，起点 0、1，黑幕开启，另一席等待，种子 42，间隔 16 帧。添加普通电厂、空指部、双重工、一座矿厂和 CMIN，建筑经场景触发转移给本席。首席部署基地，64 帧用当步采矿候选。736 帧矿车有 18 斗时主动卖矿厂，800 帧首次观察到厂消失、旧车 20 斗。本实验以主动出售保证现金恰好达到要测试的值。被敌军摧毁不发这 300，不能直接照搬初始资金。车与建筑无战损干扰，原版单位价格未覆盖。

除注明外初始 1016，卖厂到账后 1316。816 帧开价 2000 的高科或矿厂，1632 已付 1316、0 现金、进度 64%，1648 首次见 paused。64% 为第 35 步，余债 684。主组以 1760 帧为统一干预点。以下帧号为公开观测或提交帧，实际变化可在两个采样点间发生。

|处理|确认的结果|
|---|---|
|wait|到 4112 仍是 64%、0 现金。|
|hold|1760 手动暂停，1984 零钱恢复。2000 已换回 hold 候选，仍无钱推进。|
|active|1280 高科 37%、现金 570，取消后 1296 余额 1316。只改建矿厂仍在 64% 卡住。|
|cancel|1760 取消，1776 现金 1316 并开始矿厂，2608 再次暂停。|
|cancel-sell|1776 开矿厂，1792 卖多余重工。1856 见到账并扣三笔，余额 2205。3024 放置、3040 见厂。满血与 25% 血重工同样结算。|
|switch|1280 提前取消改建，2240 矿厂停顿后再卖第二重工，2752 见厂。|
|sell|816 直接开矿厂，1760 卖重工，1824 见 1000 仍暂停，1840 自动扣 38，2256 放置，2272 见厂。|
|pause-sell|1760 手动暂停矿厂，1776 卖重工。1840 钱到仍不动，1984 恢复，2016 扣 38，2448 见厂。|
|resume-sell|1984 先在 0 现金恢复，2000 卖重工，2064 已自动扣 38，2496 见厂。|
|last|只给一座重工。1760 卖最后重工，1824 高科自动消失，现金 2316。3088 见厂。无法用这组证明丢失另一前置也必然同帧退款。|
|ready|初始 1700。2064 高科完成未落地，0 钱。取消后 2080 余额 2000，3344 见矿厂，无需卖重工。|
|queued|816、832 连续点灰熊。944 活动 25%、排队 1、余额 1134，点取消。960 活动 27%、排队 0、余额 1121，第二次取消。976 余额 1316。|
|1 点短差|初始 1015，卖厂后 1315，第 34 步剩 37，进度 62% 停滞。|

### 旧车回款

cancel-sell 组中第一笔 500 在 3888 到账，由新厂的赠车带回。旧车到 4112 仍满载停在原地。dispatch 组额外记住旧车本席 id，3040 首次见厂，3088 见赠车，3120 厂满血且赠车持续空载，再次核实旧车 20 斗、有 enter 能力，发一次当前 tick 的 enter 指向己方新矿厂。3136 见旧车到泊位，3184 旧车清空、现金从 316 到 816。3888 和 4000 又各收到 500。4096 两组差额 1000。能力并不保证具体目标仍合法，重建动画、卖出、断电和靠泊争用风险见 [进厂约束](TIMING.md)。32 帧不是全局安全常数，此处还有赠车出生的公开证据。

### 核对与复现

liquidity.py 的 audit 不把提交动作当成成交。由己方已消失的建筑、现有队列阶段、重建后是否在场、货量下降重新计算余额。16 场 3706 次采样差额全为 0，含一场 2304 帧的短对照。函数仅适用于本夹具的单线、无战损、无其他支出、普通矿、无储量溢出等条件。两车一同增减可能掩盖卸货，不应把这种全局货量差当通用记账方法。另独立运行 8 项引擎测试，含原生暂停恢复参考对照、取消重定价、手动队列、厂消失、原始事件和矿厂报价，全部通过。

从仓库根目录执行。每组使用新输出目录，单次命令顺序运行。只需公开探针时不用编译 Ares。

~~~powershell
$r="sparring/rust/ares/research/rules"
python -B -m unittest discover -s $r -p test_liquidity.py
python -B "$r/liquidity.py" --out runs/ares-liquidity-check-a --frames 2304 --credits 1000 --case cancel-sell
python -B "$r/liquidity.py" --out runs/ares-liquidity-check-b --frames 4128 --case cancel-sell cancel wait hold
python -B "$r/liquidity.py" --out runs/ares-liquidity-check-c --frames 4128 --case sell pause-sell active
python -B "$r/liquidity.py" --out runs/ares-liquidity-check-d --frames 4144 --case dispatch resume-sell
python -B "$r/liquidity.py" --out runs/ares-liquidity-check-e --damaged --frames 3408 --case cancel-sell
python -B "$r/liquidity.py" --out runs/ares-liquidity-check-f --credits 1700 --frames 4400 --case ready
python -B "$r/liquidity.py" --out runs/ares-liquidity-check-g --credits 1015 --frames 3072 --case cancel-sell
python -B "$r/liquidity.py" --out runs/ares-liquidity-check-h --frames 3632 --case last switch
python -B "$r/liquidity.py" --out runs/ares-liquidity-check-i --frames 1664 --case queued
$folders=Get-ChildItem runs/ares-liquidity-check-*/* -Directory
python -B "$r/liquidity.py" --audit $folders.FullName
~~~

### 从断资现场接管

裁判从头直接启动一个带 --prelude 研究入口的 Ares 进程。WindowsRuntime.cs 的单进程配额拒绝了最初的进程内转交方案，相关失败试跑不计入实测。现行方案在 1648 帧前只按本步候选执行四条指令，分别为 0 展开、64 采矿、736 出售 GAREFN、816 开始 GATECH。此后启用自主策略，另一席持续等待。传入原版规则和美术配置。接管时已无基地车，无法通过 atlas 的出生点校验，实测保留校验并省略 atlas，仅用本席公开地形。Ares 可另开多线，自主试验不要套用单线 audit。每组 dispatch 目录含 handoff.json 的参数、二进制 SHA256，match 目录的裁判记录，ares.jsonl 与 ares.tsv 的自主诊断。两个变体需要指向同一份包含该研究入口的本地快照。

~~~powershell
$bot="runtime/ares/ares-restore-b.exe"
python -B "$r/liquidity.py" --out runs/ares-liquidity-autonomous-on --case dispatch --frames 4608 --handoff 1648 --bot $bot
python -B "$r/liquidity.py" --out runs/ares-liquidity-autonomous-off --case dispatch --frames 4608 --handoff 1648 --bot $bot --ablate recovery
~~~

2026 年 12 月 15 日用研究快照 ares-restore-b.exe，SHA256 为 E2E4181AFC0FEB6D5958DF7A6BCB532FB043311AF2CE598DA7234BF302A04CE5。两局均正常到达 4608 帧，无席位故障。从 1648 计各 185 步诊断，接管前建筑、旧车货量与暂停单一致。裁判未另存席位 trace，以下结合本席 ares.jsonl 和 results.jsonl 计数核对。

|帧|开启 recovery 的实际变化|
|---|---|
|1648|0 资金，满载 20，双重工，取消高科。|
|1664|队列空，资金 1316，新开矿厂。|
|1680|卖出 (50,86) 的重工。|
|1744|余一座重工，资金 2205。|
|2912、2928|放置矿厂 (56,86)，下一步看见，余额 316。|
|2976|出现一辆空赠车，旧车仍满载。|
|3008|请求 r:188:enter:u1:u13。裁判全局计数为一次 enter。|
|3024、3056|旧车出现在 (59,87)，仍载 20。3056 余额 1。|
|3072|旧车货量降为 0，余额 492，同步有其他生产付款，诊断报 miner_emptied。|
|4592|余额 1231，已有后续扩产及占领行为，不能把终值全归因于第一次卸矿。|

关闭 recovery 后，整个观察窗均未重建，余额 0，高科暂停在 64%，老车仍有 20 斗。对照仅表明在本次无干扰断资场景可以恢复，不证明敌人干扰下的胜率。复用脚本时保持 --features fixture 的本地构建；普通构建无需保留研究参数。
