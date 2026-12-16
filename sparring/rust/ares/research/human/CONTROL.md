# 控图与建筑延伸的可证伪假设

本页只讨论 RA Arena 中的《红色警戒 2》及《尤里的复仇》游戏。优先比较**首次兑现收入、退路和下一次可放置机会**。每个选项都和守住现有矿、保持现金、暂时侦察比较。玩家经验用于生成搜索分支，规则、当前视野与合法候选用于淘汰不成立的分支。网页版权归原作者，未确认转载许可，只保留链接、独立转述与推演。比赛目录和检索摘要均未当作看过录像。

## 联合证据

* [中文建筑延伸实例](https://www.bilibili.com/read/cv15827679/)和[中文放置讨论](https://ra2.com/information/1204623893527072768)可查索引文本，强调电厂、兵营、矿厂的组合及方向差异。[Logomonic 开局教程](https://www.logomoniclearning.com/general-strategies/2021/5/5/build-order-bo)兼谈 RA2 与 YR，用电厂或重工向矿区延伸，依地图及对手改变矿车数。[法语社区英文教程目录](https://www.cncsaga.com/en/communaute/alerte-rouge-2-multi-joueurs)单列宝石与下一矿区。三者支持比较多个建造序列，未证实固定开局最优。
* [基地车科普](https://www.bilibili.com/opus/883048097872085009)、[尤里建筑](https://www.bilibili.com/opus/631782817371521072)及 [CNCNZ 尤里单位](https://cncnz.com/games/yuris-revenge/yuris-units/)用于区分搬家和移动矿场。[基地布局](https://www.hongjing.cc/ra2-base-building-87.html)、[矿厂位置](https://ra2.com/information/1204620360165691392)和[手动卸矿经验](https://ra2.com/information/1239758723013574656)提供堵车与资金短缺的反例线索。后两项为索引文本。
* [北极圈控桥与资源](https://ra2.com/information/1043756498050142208)是其他地图经验。[科技建筑](https://cncnz.com/games/red-alert-2/tech-buildings/)与 [YR 新科技建筑](https://cncnz.com/games/yuris-revenge/new-tech-buildings/)用于辨别目标。[冰天打法讨论](https://www.uc129.com/zhanshu/1.006/29924.html)属 RA2 1.006，[多线与矿区](https://xcxzq.com/ra2tool/blog/red-alert-2-heck-freezes-over)混合版本。只能迁移到具备相同条件的局面。

### 规则与接口交叉检查

原始规则指纹见 [VALIDATION](VALIDATION.md)。下表按本机 ini/rulesmd.ini 和 ini/artmd.ini 的同名节提取代表属性，尺寸为声明值，未包含出入口、Bib、地形等额外可建性限制。自定义地图或其他版本应重新读取。

|类别|盟军|苏军|尤里|限制|
|---|---|---|---|---|
|建造厂|GACNST 4×4|NACNST 4×4|YACNST 4×4|三者可向盟友提供支点，受本局设置与关系限制|
|电厂|GAPOWR 2×2，800，+200|NAPOWR 3×2，600，+150|YAPOWR 2×2，600，+150|横向和纵向推进量不同|
|兵营|GAPILE 3×2|NAHAND 2×2|YABRCK 2×3|均 500，耗电 10|
|采矿|GAREFN 4×3，赠 CMIN|NAREFN 4×3，赠 HARV|YAREFN 2×2，可转 SMIN|前二者 2000，耗电 50。后者 1750，BaseNormal=no|
|重工|GAWEAP 5×3|NAWEAP 5×3|YAWEAP 5×3|均 2000，耗电 25|
|前置设施|GAPILL|NALASR|YAGGUN|三者 Adjacent=4、BaseNormal=no。自身较易伸出，不能作下一跳|

[规则读取](../../../../../third_party/vera20k/src/rules/object_type/reader.rs)默认 Adjacent=3、BaseNormal=true、EligibileForAllyBuilding=false。前三类、采矿和重工显式 Adjacent=2。CAOILD、CAAIRP 没有显式关闭 BaseNormal，己方占领后是潜在远端支点。CABHUT 显式关闭。核实[放置代码](../../../../../third_party/vera20k/src/sim/production/production_placement.rs)中的 cell_in_build_area_ring，**新建筑**的声明矩形外扩 Adjacent+1，扣掉内部。环内必须存在可提供范围的现存建筑的实际地面占格，另查归属、死亡、离场、层及占用顺序。无需回溯到第一个建造厂的连续链条，失去中间支点后应重新检查尚存支点。直线与斜角均以地图格计算，屏幕像素会误导。

[动作](../../../../../engines/vera/host/src/actions.rs)与[视图](../../../../../engines/vera/host/src/view.rs)有两条重要边界。其一，place 枚举围绕有限基点和范围，受 8192 次检查与动作预算约束，缺席只表示本步不能选择。其二，桥屋被显式从 capture、infiltrate、engineer_repair 的对应条件排除。模拟器内有桥屋修复流程，不能据此构造协议动作。核对[接口](../../../../../examples/cpp-sdk/arena.toml)的 mcvRedeploy、buildOffAlly、exploredTerrain。每步只绑定新鲜合法候选，发令后以实际位置、目标归属、施工或收入事件确认。不可见目标保留区间与最后观测时间。

## 可筛选的搜索分支

|编号|玩家线索转成的实验|反例、退出条件与测量|
|---|---|---|
|C01|取目标矿区反向列出可接近的声明环，每个方向取最远及紧凑落点作对照|边角坡地、不可建地面、地面支点空洞或无本步候选时放弃。统计合法率|
|C02|保留电→兵→矿及电→重工等序列，计算下一跳剩余间隙、首笔收入时间与队列机会成本|长边方向改变或延伸消耗生产预留时回退短链。比较首次兑现时的可用现金|
|C03|抢下油井、机场后重算新建范围，尝试跳过一段扩张链|未确认归属、失去目标、地堡或尤里矿场无法提供下一跳。统计减少的建造时间|
|C04|预留重工门口、矿车转向格、卸矿队列、基地车出路，放置前后比较通路|通路被占就换位或等空。实测首辆出厂到达时间和每车排队分位数|
|C05|固定节点预算，延伸搜索返回完整或截断标记。未收到候选可留短期重试任务|超时重排，不能把截断当作无解。重试应记录是否出现新落点|
|C06|按剩余矿量、往返时间、堵车、卸矿到账估算搬矿厂价值，单列赠车时点|短期资金断档可尝试提前卸矿。矿将尽或运回过迟则取消扩建，比较同一时刻净现金|
|C07|现有建造厂收起搬迁、另造基地车、原址延伸三分支比较|mcvRedeploy 关闭时删除收起分支。若目标无法展开、排队损失太大或旧矿失守则停止。到位不等于展开完成|
|C08|尤里 SMIN 移动再展开和盟苏矿车分开计时，跟踪奴隶采集及停采期|缺少展开候选或资源耗尽时回撤。不可把盟苏往返参数套用为奴隶收入|
|C09|工程师抢中立油井计一次起始金、确认的周期款与潜在支点价值|对手先到、平手顺序不明、无 capture、护送代价高则分支保守估值。工程师仅提交命令时收入为零|
|C10|夺回对方油井单算自己新增收益、对方损失和剩余支付相位|不能重复领起始金。拒绝将对手少领的钱计入己方可支配余额|
|C11|桥或狭口状态改变时清空对应路径，标记被隔离的矿与剩余返回路线|闭桥也可能隔离己方矿车。没有合法修桥动作时只比较绕行、换线、等待|
|C12|两条通路测共享瓶颈。桥前后都留观察点，优先保持可返程的分支|两条看似不同的路线共享桥口时压缩为同一风险组。未知格不当成通路|
|C13|矿区保护、抢油护送、压制对手下一扩张点按演员、目标、到达窗口联合分配|对手改用别处油井或搬家时停止空守。比较拖延其首次采集的时间与己方损失|
|C14|跨步保留已承诺队员，为撤退留余量。新信息到来或任务过期只释放受影响队员|同一工程师或同一油井不能重复占用。模拟时间跳跃、对象消失，检查是否重分配|

### 四图与十国分层采样

[四图解析](../rules/ATLAS.md)的普通矿格与宝石格分别计数，[席位限定](../../../../../docs/evaluation.md)也不能从录像外推。下列策略是假设，须双席交换、同预算跑对照，记录首笔回款、首次成功放置、丢矿时长和有效分线次数。没有做真人胜率验证。

|编号及地图|原版初始计数与网上证据|对照假设及反例|
|---|---|---|
|C15 沙丘一角 PCOFDUNE 0/1|266 普通、45 宝石、7 区，四井一机场。[英文图库](https://cncmaparchive.org/game/YR?category=13&sort=recent)与[比赛分集](https://www.bilibili.com/video/BV1EvztB6E4s/)只核对 Little Piece of Dune 名称或对战背景|比较优先油井、机场和家矿。机场是否带来额外部署机会需看动作，若抢占失败不预支远端建造收益|
|C16 万福玛利亚 XHAILMARY 0/1|229 普通、39 宝石、5 区，十二井。[RA2 地图说明](https://www.cnclabs.com/downloads/details/846/)与[尤复赛事索引](https://www.bilibili.com/video/BV1FijL6QENu/)只支持对向起点背景或图名|按到达窗口与风险配工程师，比较同路护送和双向取井。即使十二井存在也受兵营、现金和先到顺序限制|
|C17 埃及之旅 TOUROFEGYPT 1/4|914 普通、112 宝石、16 区，无该解析器识别的八类科技目标。[XWIS 位置手册](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/)与[中文高地讨论](https://www.hongjing.cc/ra2-egypt-200.html)为检索摘要，偏多人|比较先推近矿、先上高地与保持机动。单挑没有队友补位，若绕路太长则放弃抢高地|
|C18 宝石冰天 XMP32S8 0/6|1237 普通、251 宝石、27 区，未识别科技目标。[冰天速推](https://m.duote.com/tech/6/17997.html)及[地图运营](https://xcxzq.com/ra2tool/blog/red-alert-2-heck-freezes-over)版本不一|比较先宝石、先保矿、侧翼探索。大图可能遭遇提前速推。不要套用四人改图的起点或矿量|

每国在四图上都保留普通路线。下列为按[盟军](https://cncnz.com/games/red-alert-2/allied-structures/)、[苏军](https://cncnz.com/games/red-alert-2/soviet-units/)、[苏军步兵](https://cncnz.com/games/red-alert-2/soviet-infantry/)、[尤里](https://cncnz.com/games/yuris-revenge/yuris-structures/)及本局科技条件构造的追加对照，尚未验证收益。

* 美国比较空降占点与护矿，机场增益须核对独立冷却。韩国比较空中干预远矿和资金留给首扩。法国比较从油井延伸与主基地连建，缺电时延后。德国按敌方车辆路线调预备队，步兵为主时取消。英国按可见工程师与抢井窗口决定是否额外出狙击手。
* 伊拉克比较限制矿口时间与己方绕行损失。利比亚比较专属车辆引发的转防与自身生产延误。古巴比较运输分线和常规抢矿，缺载具或绕路时退出。苏俄按地形与正面压力比较专属单位和普通护矿。尤里需单独计移动矿场、回收收益与占领目标，不能把无支点的矿场误当成伸展链。
* 已见对手偏向一波时，单独保留近矿防御与提前侦察，再给抢油、分线分配剩余预算。统计每种技能的可用窗口、申请、打断、兑现次数，不能按整局胜率删除罕见机会。

## 可复现验证

从仓库根运行，不需要原版资源。

```powershell
python -B sparring/rust/ares/research/human/check_control.py
python -B -m unittest discover -s sparring/rust/ares/research/human -p test_control.py
```

[模型](check_control.py)和[11 项测试](test_control.py)均已运行。C01–05 候选受限的单起始格夹具得到 17 时间单位、3100 成本，预留出口后此集合无解。C06–08 虚构普通往返车每轮 8+双程+排队，700 一次，90 时间单位内旧路 3 次，新路 7 次，扣掉 600 机会损失，净增 2200。矿只剩两次变为 −600，排队 20 变为 −1300。mobile 只检验许可分支，未拟合奴隶、超时空回矿与真实建造速度。C09–10 按[既有经济验证](VALIDATION.md)的基准金额，中立首占即净加 500，玩家间转手需 25 次实付才抵 500，未含护送与失去队列价值。C11–12 四邻路径 4 步，断桥无路，另一夹具有 6 步绕路。C13–14 合成收益 700 的双线在晚一拍时切到 600 的护送，窗口全过期归零。出口是人工保留格，未建模真实寻路、敌手应对、桥修复、跨帧执行、地形高差和占领竞争。C15–18 仅静态分层，未用模型制造对局结论。

另运行本机已编译 VERA20K 模拟器测试包，SHA-256 为 AC83274E4F8189E50E8D03690D10AC2C57F67464A2C594EB315BC847BCC72DD2。与 Ares 默认测试隔离，包或素材不存在时报告跳过。首测 8 项通过，另 1 项因 runtime/yr 缺 Hills.mmx 及同名替代地图阻塞。由本机零售 multi.mix 中 Hills.map 准备同内容 Hills.mmx 后，复验日志确认 retail_hills_engineer_enters_hut_and_repairs 通过。模拟器支持修桥仍受上文动作限制。此处仅是 VERA20K 回归，没有运行原版游戏进程。

```powershell
$sim='runtime/ares/engine-check/debug/deps/vera20k_sim-89494a70a5d320b7.exe'
$env:RA2_DIR=(Resolve-Path runtime/yr).Path
$env:VERA20K_REQUIRE_RETAIL_ASSETS=1
$env:VERA20K_REQUIRE_RETAIL_INI=1
& $sim --include-ignored --nocapture --test-threads 2 adjacent_range base_normal_false build_off_ally_ mcv_redeploy_option a_deployed_yard_completes collapsing_a_repaired_span ordinary_engineer_repair_consumes_mapgen
$env:RA2_DIR=(Resolve-Path runtime/ares/rules/carrier-hills).Path
& $sim --include-ignored --nocapture --test-threads 2 retail_hills_engineer_enters_hut_and_repairs
```
