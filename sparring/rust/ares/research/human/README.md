# RA Arena · Ares 人类游戏技巧调查

新增[队形与建筑布局](FORMATION.md)和[运行时覆盖清单](COVERAGE.md)。下文保留初始调查阶段的候选，最新执行证据以覆盖表为准。

[专项验证与可复验脚本](VALIDATION.md)覆盖自动手牛、动态多线、地堡抗伤、断电、卡攻速、控图及三类游戏资金收益。下表保留初始假设，Y09 在当前主机有明确限制。部分机制已独立核对，完整技巧仍待实战验证。

本批从 30 个公开页面提取了 78 条可验证的候选行为，覆盖十国。重点包括蜘蛛绕行、工程师搭车、临时控制、间谍偷星和培养精英。全部是**尚未在 VERA20K 实测的研究假设**。此目录只供研发参考，不能装入纯规则知识库或自动启用任何技能。链接指向原作，表中的对照实验是 Ares 的设计建议。

## 阅读和验证约定

- 来源列的编号链接直达原文。文末列出版本与资料性质。RA2 表示基础版，YR 表示《尤里的复仇》。混合资料可能含不同补丁、平台选项和玩家房规。正式验收以当局生效规则、地图和引擎行为为准。
- 先查单位、科技和可用指令。游戏支持、协议能表达、回执受理、实际效果、长期收益五项分别记录。无法观察的结果标为未知。无法下令时保留条目并标为接口缺口，不用近似成功替代。玩家热键只说明意图，不要求模拟键盘或界面。
- 先用合成局面测正例、反例和中断恢复，再用相同地图、出生点、国家、选项及种子的配对局比较启用与禁用。记录机会数、启动数、完成数、确认生效数、退出原因、净资产差和回本帧。多次重复覆盖不同种子。独立技能场景不得因整局胜率波动而删除。
- “偷车”存在歧义。D06–D08 涵盖运输工程师取得建筑，D13 是临时控制，D14 是展开后的建造厂。未找到足以把这些词统一映射成原版任意车辆窃取指令的证据。另行保留具体录像核实需求。
- 蜘蛛绕行与养星包含从多条玩家经验组合出的假设。中立医院、间谍科技、载客回收是容易混用版本的案例。不得套用社区中流传的固定倍数、帧数、无限资金结论、漏洞或修改器。全图特权对局另评侦察、视野与分心价值。


## 运营、主动侦察和地图资源

| ID | 来源 | 玩家操作或机制 | 建议的合成场景与观测量 |
|---|---|---|---|
| E01 | [0](https://forums.cncnet.org/topic/12733-what-is-the-build-order-for-soviets-in-red-alert-2-yuris-revenge/) [1](https://forums.cncnet.org/topic/5096-incomplete-from-2007-yr-soviets-handbook/) | 苏联重工首件随局势变化 | 切换对手快开与补经济两种脚本，比较首笔回款、产线断供帧和第一波损失。 |
| E02 | [0](https://forums.cncnet.org/topic/12733-what-is-the-build-order-for-soviets-in-red-alert-2-yuris-revenge/) [2](https://forums.cncnet.org/topic/8992-give-a-tip-to-a-new-player-on-cncnet/) | 加盖矿场拿车后出售 | 与保留分矿、重工直接造车三组对照，核算净支出及矿车绕路，不预设出售最优。 |
| E03 | [1](https://forums.cncnet.org/topic/5096-incomplete-from-2007-yr-soviets-handbook/) | 接近断钱时暂缓次要建筑 | 让下笔矿款早到或迟到，比较暂停和保持并行的关键产物完成帧，再查能否自动恢复。 |
| E04 | [1](https://forums.cncnet.org/topic/5096-incomplete-from-2007-yr-soviets-handbook/) | 未满载回矿缓解现金缺口 | 改变当前装载量和下笔支出，检查提前回款是否真的避免断供。 |
| E05 | [1](https://forums.cncnet.org/topic/5096-incomplete-from-2007-yr-soviets-handbook/) | 悬崖两侧矿格不能按直线排序 | 构造直线更近但需绕路的矿区，测完整采运周期。 |
| E06 | [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) [5](https://www.bilibili.com/read/cv2281640) | 盟军回矿分流 | 同一时刻多车满载，对比单矿与多矿的卸货排队及下一趟出发点。 |
| E07 | [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) | 盟军精炼设施的回本窗口 | 切换矿量和剩余局长，比较净现金及延误产物，资源枯竭前仍未回本即负例。 |
| E08 | [18](https://cncnz.com/games/yuris-revenge/new-soviet-structures/) | 苏联工业工厂的投产时机 | 分开观察已有订单和新订单的价格、生产帧、电力余量，核验不同产品是否适用。 |
| E09 | [2](https://forums.cncnet.org/topic/8992-give-a-tip-to-a-new-player-on-cncnet/) [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | 移动奴隶矿场跟随矿区 | 让当前矿区逐渐枯竭，对照原地和迁移的空窗、部署成功率及新矿回款。 |
| E10 | [2](https://forums.cncnet.org/topic/8992-give-a-tip-to-a-new-player-on-cncnet/) [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) | 按阵营选择开图角色 | 比较地面和空中探索的首次发现时间、已知区域、损失及经济延误。全图特权另成一组。 |
| E11 | [25](https://cncnz.com/games/red-alert-2/tech-buildings/) [0](https://forums.cncnet.org/topic/12733-what-is-the-build-order-for-soviets-in-red-alert-2-yuris-revenge/) | 抢油井 | 分别设置短持有和长期持有，区分占领瞬时奖励与后续收入，扣除工程师及运输成本。 |
| E12 | [14](https://cncnz.com/games/yuris-revenge/new-tech-buildings/) | 占领民用电厂 | 电力紧张和充足时分别测下一栋建筑的完成帧，失去电厂时验证重新供电。 |
| E13 | [14](https://cncnz.com/games/yuris-revenge/new-tech-buildings/) | 占领机械维修厂或医院 | 并列受损载具与步兵，比较全地图恢复对象与占领失效后的恢复行为。 |
| E14 | [14](https://cncnz.com/games/yuris-revenge/new-tech-buildings/) | 秘密实验室改变可生产内容 | 不同局面占领同类建筑，按真实新增生产候选重规划，丢失后清理失效订单。 |
| E15 | [25](https://cncnz.com/games/red-alert-2/tech-buildings/) [14](https://cncnz.com/games/yuris-revenge/new-tech-buildings/) | 医院的原版与资料片差异 | 将需入内恢复与自动恢复作为互斥假设，先做版本鉴别。 |
| E16 | [2](https://forums.cncnet.org/topic/8992-give-a-tip-to-a-new-player-on-cncnet/) | 增设工厂 | 高收入、低收入各测工厂数变化对实际交付量和现金最低值的影响。 |
| E17 | [11](https://www.uc129.com/zhanshu/1.006/29924.html) [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) | 多组独立发展与行动 | 同一局面比较单集结与多任务，记录产线空闲、各任务完成率和净资产差，不用指令数代替收益。 |
| E18 | [9](https://www.uc129.com/zhanshu/yuri/11457.html) | 建筑完成即放置 | 令首选地格临时被占，比较备用点与持续等待的队列阻塞帧。 |


## 蜘蛛、运输、工程师与“偷车”

| ID | 来源 | 玩家操作或机制 | 建议的合成场景与观测量 |
|---|---|---|---|
| D01 | [3](https://forums.cncnet.org/topic/8143-soviet-vs-yuri/) [28](https://www.gamersky.com/handbook/200803/99732.shtml) | 蜘蛛绕行（综合推演） | 给 DRON 两条可达路，中途发全局集结，比较独立绕行与随队的抵达率、额外帧、实际寄生率。资料只启发候选，未证明绕路更强。 |
| D02 | [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) [6](https://www.bilibili.com/opus/221356610075704401) | 观察 HARV 卸货阶段 | 分别在采矿、返程、卸货时申请同一交互，比较引擎受理、寄生事件与下一次回款。 |
| D03 | [5](https://www.bilibili.com/read/cv2281640) | CMIN 回矿解除寄生的玩家说法 | 有无矿场各测一次，跟踪宿主和 DRON 后续状态。对象改名或消失不算成功。 |
| D04 | [20](https://cncnz.com/games/red-alert-2/soviet-units/) | 区分寄生后宿主消失的原因 | 构造不同结束事件，检验蜘蛛是否重新出现、是否可以再次分派。 |
| D05 | [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) [3](https://forums.cncnet.org/topic/8143-soviet-vs-yuri/) | 蜘蛛独立侦察与任务切换 | 对比首件蜘蛛和首件矿车，记录开图收益、对方发展延迟和己方损失，空跑必须回收任务。 |
| D06 | [30](https://www.gamersky.com/handbook/200803/99739.shtml) [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) | 工程师与蜘蛛同乘履带车 | 分别测试目标保持建筑、变为移动基地车、已离场三个分支，校验原任务失效时各乘员能否改派。 |
| D07 | [28](https://www.gamersky.com/handbook/200803/99732.shtml) [29](https://www.gamersky.com/handbook/200803/99737.shtml) | 工程师搭车接续占领 | 让步兵先到或车辆先到，并改变卸载空间，验证上车、出发、卸载、占领和归属确认的次序。 |
| D08 | [28](https://www.gamersky.com/handbook/200803/99732.shtml) | 占领重工后的生产衔接 | 检查所属方、可生产列表、出厂位置与下一件交付。若不能切换主工厂则单独标记接口限制。 |
| D09 | [27](https://www.bilibili.com/opus/300294436781108506) [16](https://cncnz.com/games/yuris-revenge/yuris-units/) | 工程师修桥改变区域连通 | 桥断前后分别规划路径，只有通行成功才算恢复，未修复时不得继续向旧路线派车。 |
| D10 | [27](https://www.bilibili.com/opus/300294436781108506) [15](https://cncnz.com/games/yuris-revenge/new-allied-units/) | 工程师在维修和占领间切换 | 同一工程师有 IFV 与建筑两个任务，检查独占、下车和任务释放，禁止同时计两份收益。 |
| D11 | [33](https://www.bilibili.com/opus/383515264997202832) [28](https://www.gamersky.com/handbook/200803/99732.shtml) | 夜鹰转运替代地面搭载（综合推演） | 同一目标改变水陆连通，验证载员资格、空车不发、乘员接续任务和两种方式的成本。 |
| D12 | [10](https://www.uc129.com/zhanshu/1.006/30050.html) [30](https://www.gamersky.com/handbook/200803/99739.shtml) | 防偷时不盲目收起建造厂 | 模拟空载、单工程师和混合载荷，比较保留与重新部署后建筑、生产和存活状态。 |
| D13 | [16](https://cncnz.com/games/yuris-revenge/yuris-units/) [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | “偷车”解释之一为临时心控 | 检查原主、现主和控制者三方关系，控制结束立刻撤销旧指令，拒绝按永久获得的资产计分。 |
| D14 | [28](https://www.gamersky.com/handbook/200803/99732.shtml) [30](https://www.gamersky.com/handbook/200803/99739.shtml) | “偷车”另作工程师取得展开后的基地 | 分别以移动、展开和再收起状态验证哪些对象可占领。不可把玩家俗称推导成任意载具通用动作。 |
| D15 | [28](https://www.gamersky.com/handbook/200803/99732.shtml) [11](https://www.uc129.com/zhanshu/1.006/29924.html) | 多线牵制的注意力假说 | 相同资源下与单线脚本做配对实验，分别看资源调动与任务完成率。人类分心效果不可直接转给全图 Bot。 |


## 伪装、间谍和升星

| ID | 来源 | 玩家操作或机制 | 建议的合成场景与观测量 |
|---|---|---|---|
| S01 | [8](https://www.bilibili.com/opus/365703185223563254) | 间谍显式伪装 | 分别给出合法与缺失的伪装对象，检查移动之后的伪装状态。失去目标不得沿用旧别名。 |
| S02 | [8](https://www.bilibili.com/opus/365703185223563254) | 电力类渗透 | 对照正常、已断电和恢复期，记录实际停电区间及其间受影响的建筑活动，禁止重复计时。 |
| S03 | [8](https://www.bilibili.com/opus/365703185223563254) | 矿场渗透 | 对手现金为零、少量和充足三组，单独记录双方资金变化，扣除本方任务花费。 |
| S04 | [8](https://www.bilibili.com/opus/365703185223563254) | 兵营偷星 | 渗透前排队、渗透后新排队、不可晋升步兵三组，查出厂初始星级。 |
| S05 | [8](https://www.bilibili.com/opus/365703185223563254) | 重工偷星 | 已有载具和后续新产载具分组，分别记录首辆受益时间、受益数量和任务回本。 |
| S06 | [8](https://www.bilibili.com/opus/365703185223563254) | 实验室偷科技 | 交换双方阵营与生产前置，比较成功前后新增候选和可实际交付的产品。 |
| S07 | [8](https://www.bilibili.com/opus/365703185223563254) | 雷达类渗透 | 普通探索和全图特权分别测实际探索变化，特权观察不变时不能推断普通席位也不变。 |
| S08 | [8](https://www.bilibili.com/opus/365703185223563254) | 超武倒计时变化 | 关闭超武、充能中、已就绪分别记录计时器和后续可用帧，无可用对象时禁止发起。 |
| S09 | [26](https://www.bilibili.com/opus/986267101302882374) | 按价值估计升级进度 | 让同型单位分别获得不同价值的游戏击破，测升星边界上下各一例，无经验字段时保留区间估计。 |
| S10 | [26](https://www.bilibili.com/opus/986267101302882374) | 升星效果分单位测量 | 同型普通、一星、三星对照移动、恢复及输出，额外选取资料列出的例外单位。 |
| S11 | [26](https://www.bilibili.com/opus/986267101302882374) [6](https://www.bilibili.com/opus/221356610075704401) | 升星后价值可能随角色变化 | 在不同任务中对照普通和精英 HARV 的采集、存活和任务表现，禁止固定全局乘数。 |
| S12 | [26](https://www.bilibili.com/opus/986267101302882374) [23](https://cncnz.com/games/red-alert-2/allied-structures/) | 让经验与保星（综合推演） | 比较自然完成与指定可晋升单位完成时的实际经验归属、己方损失与拖延帧。 |
| S13 | [23](https://cncnz.com/games/red-alert-2/allied-structures/) [24](https://cncnz.com/games/red-alert-2/soviet-structures/) [15](https://cncnz.com/games/yuris-revenge/new-allied-units/) | 保星维修的净收益 | 比较维修厂、工程师 IFV 与继续执行任务的成本、离队时长、复归和存活，不允许永久退出编队。 |
| S14 | [8](https://www.bilibili.com/opus/365703185223563254) [26](https://www.bilibili.com/opus/986267101302882374) | 渗透成长收益延迟结算 | 将后续生产规模改为零、少量和大量，检查预期收益与已兑现收益分账，避免重复记账。 |


## 十国特色与跨阵营组合

| ID | 来源 | 玩家操作或机制 | 建议的合成场景与观测量 |
|---|---|---|---|
| N00 | [23](https://cncnz.com/games/red-alert-2/allied-structures/) [9](https://www.uc129.com/zhanshu/yuri/11457.html) | 0 美国 · 空降接管 | 改变空投位置与落地时点，等待行动资格出现再申请部署，统计落地后闲置帧和重复请求。 |
| N01 | [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) | 1 韩国 · 第二机场与先攀科技 | 对照两条路线，测黑鹰可用架次、返航装填空窗、空位浪费和科技延迟。 |
| N02 | [11](https://www.uc129.com/zhanshu/1.006/29924.html) [23](https://cncnz.com/games/red-alert-2/allied-structures/) | 2 法国 · 巨炮时机 | 冰天争中与留家发展分组，比较早建、延后建和不建的电力、经济与地图收益。 |
| N03 | [7](https://www.bilibili.com/opus/221744849351166046) | 3 德国 · 坦克杀手配比 | 更换敌方单位类别，等预算比较纯编队与混编的游戏交换比，出现矿车不自动等同普通载具。 |
| N04 | [15](https://cncnz.com/games/yuris-revenge/new-allied-units/) [26](https://www.bilibili.com/opus/986267101302882374) | 4 英国 · 狙击手与 IFV | 分别单独行动、装载、卸载，核对 IFV 角色切换和经验归属，按星级分开记录。 |
| N05 | [20](https://cncnz.com/games/red-alert-2/soviet-units/) | 5 利比亚 · 自爆卡车专项任务 | 只在可生产时生成候选，记录是否错误纳入常规集结，按成功、未到达、己方游戏损失分类。 |
| N06 | [10](https://www.uc129.com/zhanshu/1.006/30050.html) [20](https://cncnz.com/games/red-alert-2/soviet-units/) | 6 伊拉克 · 辐射工兵展开与收起 | 在移动、部署和撤销任务之间切换，验证己方路径是否更新及任务退出条件。 |
| N07 | [20](https://cncnz.com/games/red-alert-2/soviet-units/) [29](https://www.gamersky.com/handbook/200803/99737.shtml) | 7 古巴 · 恐怖分子与履带车 | 作为专属载荷检验运输资格、容量、卸载及任务终止后的状态清理。 |
| N08 | [20](https://cncnz.com/games/red-alert-2/soviet-units/) [24](https://cncnz.com/games/red-alert-2/soviet-structures/) | 8 俄国 · 磁能坦克与磁暴步兵区分 | 核验哪种角色能为线圈充电，低电力和恢复时各测一次，防止因游戏名称相似混用技能。 |
| N09 | [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | 9 尤里 · 双电厂分配驻员 | 相同总驻员集中与分散两组，在单厂失效后比较供电余量、撤员与补员成本。 |
| A01 | [15](https://cncnz.com/games/yuris-revenge/new-allied-units/) | 盟军重装大兵部署 | 切换移动与部署状态，分开检验驻军资格与恢复移动能力。 |
| A02 | [15](https://cncnz.com/games/yuris-revenge/new-allied-units/) | 遥控坦克跨水域 | 保持供电、断电、控制中心消失三组，检查水面单位状态与后续可达性。 |
| A03 | [15](https://cncnz.com/games/yuris-revenge/new-allied-units/) [35](https://cncnz.com/features/technical-support-help-guides/red-alert-2-yuris-revenge-patch-version-1001/) | 战斗要塞乘员协同 | 空载、单一乘员、混合乘员比较任务表现，载具丢失时清理乘员租约与控制关系。 |
| A04 | [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) | 超时空转换 | 按不同地表、占用状态和单位移动类别验证转移后单位归属、目的格与原路线失效。 |
| A05 | [31](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) | 盟军对尤里改变科技转型 | 对手出现飞碟和未出现两组，比较过早固定转型和按实际单位组成调整的表现。 |
| R01 | [18](https://cncnz.com/games/yuris-revenge/new-soviet-structures/) | 苏联驻兵碉堡 | 未驻军、部分驻军、撤空分别核对建筑效用，避免空壳被算成满员。 |
| R02 | [13](https://cncnz.com/games/yuris-revenge/new-soviet-units/) | 武装直升机模式切换 | 可降落、不可降落和中途改令分组，检查飞行与展开状态、重新起飞和租约恢复。 |
| R03 | [18](https://cncnz.com/games/yuris-revenge/new-soviet-structures/) | 侦察机开图 | 检查不同飞行路径增加的有效探索格，已知全图时折减收益。 |
| R04 | [18](https://cncnz.com/games/yuris-revenge/new-soviet-structures/) | 力场护盾的供电代价 | 对照启用与等待两组，记录建筑存续、停电造成的生产损失和计时变化。 |
| R05 | [24](https://cncnz.com/games/red-alert-2/soviet-structures/) [23](https://cncnz.com/games/red-alert-2/allied-structures/) | 船厂兼顾生产与修理 | 受损船只有无可达船厂分别验证，比较恢复时间、开销及船厂排队。 |
| Y01 | [16](https://cncnz.com/games/yuris-revenge/yuris-units/) [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | 尤里回收临时控制对象 | 对照保留与回收，检查回款和控制名额释放，失去归属的对象立即停止派单。 |
| Y02 | [35](https://cncnz.com/features/technical-support-help-guides/red-alert-2-yuris-revenge-patch-version-1001/) [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | 回收载具及乘员结算 | 用空载和带乘员两局复验补丁中的差异，禁止按车价固定估算。 |
| Y03 | [16](https://cncnz.com/games/yuris-revenge/yuris-units/) | 精神控制车过载 | 围绕游戏控制上限构造三组，验证过载、恢复及旧控制解除事件。 |
| Y04 | [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | 心灵控制塔断电 | 断电和重新供电后重新确认所控对象，禁止复用过期的己方对象标识。 |
| Y05 | [16](https://cncnz.com/games/yuris-revenge/yuris-units/) | 飞碟悬停的持续效果 | 分别在电厂、矿场与普通建筑上验证状态和资金变化，飞离后确认结束。 |
| Y06 | [16](https://cncnz.com/games/yuris-revenge/yuris-units/) | 磁电坦克与悬空状态 | 检查被牵引对象落地前后的位置、控制资格和原计划可行性。 |
| Y07 | [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | 坦克碉堡的入驻资格 | 用不同底盘和已占用设施作负例，退出后重新加入机动队。 |
| Y08 | [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | 克隆缸生产计数 | 跨兵种核对一次生产产生的对象数量、归属及实际资金差，避免重复下单。 |
| Y09 | [32](https://forums.cncnet.org/topic/10935-what-makes-yuri-overpowered/) [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | 基因突变与回收的玩家争论 | 按超武开关和可用步兵数分层，扣掉替代用途与等待成本，不预设无限收入。 |
| Y10 | [16](https://cncnz.com/games/yuris-revenge/yuris-units/) | 雷鸣潜艇的海陆任务切换 | 更换目标类别与水域连通关系，核对引擎合法候选和不可达任务退出。 |
| Y11 | [16](https://cncnz.com/games/yuris-revenge/yuris-units/) [17](https://cncnz.com/games/yuris-revenge/yuris-structures/) | 移动矿场失去所属关系 | 换矿、收起、矿场失去三个事件后重新统计奴隶与矿场，不能将临时缺员算永久经济损失。 |

## 来源索引

编号沿用调研时的页面序号，跳号表示未采用。论坛帖子和旧攻略可用于生成候选，资料站用于核对机制与版本。来自同一作者的多篇文章不能算作多份独立证据。

| 编号 | 版本 | 站点与原文 |
|---|---|---|
| 0 | YR | [forums.cncnet.org · 苏联开局与对手快慢的讨论](https://forums.cncnet.org/topic/12733-what-is-the-build-order-for-soviets-in-red-alert-2-yuris-revenge/) |
| 1 | YR | [forums.cncnet.org · 2007 苏联手册（未完稿），经济调度与矿车控制](https://forums.cncnet.org/topic/5096-incomplete-from-2007-yr-soviets-handbook/) |
| 2 | 混合 | [forums.cncnet.org · 新玩家建议串，侦察、矿场与多工厂](https://forums.cncnet.org/topic/8992-give-a-tip-to-a-new-player-on-cncnet/) |
| 3 | YR | [forums.cncnet.org · 苏联对尤里的分歧与蜘蛛运用](https://forums.cncnet.org/topic/8143-soviet-vs-yuri/) |
| 5 | 混合 | [www.bilibili.com · 烈葱 · 超时空采矿车](https://www.bilibili.com/read/cv2281640) |
| 6 | 混合 | [www.bilibili.com · 烈葱 · 武装采矿车](https://www.bilibili.com/opus/221356610075704401) |
| 7 | 混合 | [www.bilibili.com · 烈葱 · 坦克杀手](https://www.bilibili.com/opus/221744849351166046) |
| 8 | 分版 | [www.bilibili.com · 烈葱 · 间谍，各类建筑效果与版本差异](https://www.bilibili.com/opus/365703185223563254) |
| 9 | YR | [www.uc129.com · 独孤慕仁 · 快捷键与编队](https://www.uc129.com/zhanshu/yuri/11457.html) |
| 10 | RA2 | [www.uc129.com · 自由者026 · 伊拉克开局与工程车应对](https://www.uc129.com/zhanshu/1.006/30050.html) |
| 11 | 混合 | [www.uc129.com · 战队玩家对战经验，冰天与多线](https://www.uc129.com/zhanshu/1.006/29924.html) |
| 13 | YR | [cncnz.com · 苏联新增单位](https://cncnz.com/games/yuris-revenge/new-soviet-units/) |
| 14 | YR | [cncnz.com · 新增及变化的中立科技建筑](https://cncnz.com/games/yuris-revenge/new-tech-buildings/) |
| 15 | YR | [cncnz.com · 盟军新增单位及多功能步兵车变化](https://cncnz.com/games/yuris-revenge/new-allied-units/) |
| 16 | YR | [cncnz.com · 尤里单位](https://cncnz.com/games/yuris-revenge/yuris-units/) |
| 17 | YR | [cncnz.com · 尤里建筑](https://cncnz.com/games/yuris-revenge/yuris-structures/) |
| 18 | YR | [cncnz.com · 苏联新建筑与支援能力](https://cncnz.com/games/yuris-revenge/new-soviet-structures/) |
| 20 | RA2 | [cncnz.com · 苏联单位与特色单位](https://cncnz.com/games/red-alert-2/soviet-units/) |
| 23 | RA2 | [cncnz.com · 盟军建筑与支援能力](https://cncnz.com/games/red-alert-2/allied-structures/) |
| 24 | RA2 | [cncnz.com · 苏联建筑、维修与海军](https://cncnz.com/games/red-alert-2/soviet-structures/) |
| 25 | RA2 | [cncnz.com · 中立科技建筑](https://cncnz.com/games/red-alert-2/tech-buildings/) |
| 26 | 混合 | [www.bilibili.com · 全单位升星情况与例外](https://www.bilibili.com/opus/986267101302882374) |
| 27 | 混合 | [www.bilibili.com · 烈葱 · 工程师](https://www.bilibili.com/opus/300294436781108506) |
| 28 | YR | [www.gamersky.com · 游民星空 · 偷与防别人偷](https://www.gamersky.com/handbook/200803/99732.shtml) |
| 29 | YR | [www.gamersky.com · 游民星空 · 防空履带车特点](https://www.gamersky.com/handbook/200803/99737.shtml) |
| 30 | YR | [www.gamersky.com · 游民星空 · 实战技术](https://www.gamersky.com/handbook/200803/99739.shtml) |
| 31 | 混合 | [forums.cncnet.org · CnCNet 玩家 FAQ（PDF），重点看第 6、9–17 页](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) |
| 32 | YR | [forums.cncnet.org · 尤里长期经济与回收厂的玩家争论](https://forums.cncnet.org/topic/10935-what-makes-yuri-overpowered/) |
| 33 | 混合 | [www.bilibili.com · 烈葱 · 夜鹰直升机](https://www.bilibili.com/opus/383515264997202832) |
| 35 | YR | [cncnz.com · CNCNZ 汇编的 YR 补丁历史，含 1.001 行为修正](https://cncnz.com/features/technical-support-help-guides/red-alert-2-yuris-revenge-patch-version-1001/) |
