# Ares · RA Arena 独立 Rust 陪练

Ares 是独立 Cargo 工作区中的可信陪练。默认局部搜索使用非对称动作抽象，预算为 192 个候选节点和最多 4 个自由对象。离线对照显式传入 `--planner asymmetric --nodes 96 --free 4`。开局经济、战略、战役任务和专项控制分别维护状态。每次只从本席当前合法动作、历史观测和获准的静态资料作决定。现阶段不能据一张图的胜负推断十国对全部对手的胜率。

## 开局争夺富矿

默认启用 `field-race`，用 `--ablate field-race` 单独关闭。需要静态矿区、地形和规则资料，首车迁移还需房间明确允许重新展开。开局枚举全图的矿区，按矿量、矿种单价与已经观测到的消耗估算剩余价值。初始筛选值为全图初始矿值的 15% 和 12,000 资金，排除家门口及已有矿场覆盖的矿区。随后检查基地落点、同高程扩建空间、矿车通路和可达性。地图名称、指定出生编号和中心坐标均不参与决策。

对每个候选区比较基地车行程与对手从已知重工、基地或推测出生方向抵达的时间。按每个贝叶斯假设分别计算在此时间差内资金、产能共同允许的增援，再按概率求和，结合已发现的威胁估算护卫需求。关闭贝叶斯模块后使用普通经济估计。路径耗时、到场比例和筛选阈值均为待校准的启发式参数。

首重工建成后，保留采矿能力，优先补护卫并等建筑队列完成。对方已在目标区展开时安排护送与施压。仅在观察到敌方基地车向目标区移动、截击仍有机会且卖出后可维持生产时考虑卖基地。进入抢矿或截击状态后，使用当步合法动作和原有战斗控制器执行。通过 `--record-economy` 和 `--diagnostics` 查看 `reserveFields.race`，其中 `eta` 与 `enemyEta` 以帧计，`shareBps` 以万分比计。事件 `field_first_yard`、`field_contest`、`field_sell_intercept` 表示发起尝试。检查后继观测的基地、矿场、矿车货量和比赛结果才能分别确认落地、采矿和胜负。

### 迁移、产能和兵线

基地车迁移与常规矿车跨区调动共用行程记录。寻路器先校验转折点之间的可通行性，再将安全路段合并为单次原生路径点指令。直线可一次到达时允许单点行军。只有实际通过仲裁的移动才会保留行程。路径走完、目标改变、出现威胁、指令被替换或停滞时重新规划。护卫沿途跟随，接近展开位置时让出基地占地。

新基地邻近可采矿区，且能缩短增援距离时，经济层按当地已有建筑安排矿场、供电、重工和兵营，检查出口并在可用时选择主要生产建筑。常规矿车按矿种价格、剩余矿量、往返和卸货周期分配。多个卸货口可同时服务同一片矿，矿量只计一次。带货矿车先卸货，空车跨区前比较额外收入和迁移损失。尤里奴隶矿场仍使用独立采矿模型。

普通陆地兵线最多保留四个出发区域，取自生产建筑和战斗集群。每次只额外重算一个区域的通道，部队以当前附近的通道规划行军。战役级护送和集结使用各自的路线。查看 `fronts.origins`、`reserveFields.productionHub`、`reserveFields.allocation` 和 `reserveFields.unloadSlots` 可核对出发区域、前线产能位置和采矿分配。主厂切换以回放中的 `TogglePrimaryFactory` 和后续出兵位置交叉验证。

## 第一次运行

在仓库根目录进入本目录。使用仓库指定的 Rust 1.98.0、Cargo、rustfmt、Clippy 和 Python 3.11+。首次在空缓存环境运行 fetch 需要联网。

```powershell
Set-Location sparring/rust/ares
cargo fetch --locked
cargo test --workspace --locked --offline
python check_boundaries.py
cargo build --profile fast --locked --offline -p ares-bot
'BOOT','{"tick":0}' | & ../../../runtime/ares/target/fast/ares-bot.exe --wait
```

应收到 ready 和对应 tick 的空 actionIds。Linux 下从同一目录执行 `printf 'BOOT\n{"tick":0}\n' | ../../../runtime/ares/target/fast/ares-bot --wait`。该输入只测试传输，默认策略需要完整观测。

请在本目录运行 Cargo，才能读取项目的 .cargo/config.toml。默认产物写入仓库 runtime/ares/target。只从根目录传 --manifest-path 时 Cargo 不会自动读取子目录的配置，需显式指定 --target-dir runtime/ares/target。不要将产物放进源码目录。

## 建筑目标和提前出击

Ares 对局进程默认协商 `match-info-v1`，从首步观测缓存 `matchInfo.mode`。配置中显式指定 `gameMode` 为 `yr:navalwar` 时启用海战策略，指定 `yr:megawealth` 时启用巨富经济及跨水运输、岛屿侦察等策略。标准、生死斗、未知模式和未提供模式信息的对局沿用原有策略。地图、矿场候选和队列状态均不决定模式。

使用 `--rules` 和 `--art` 提供规则及建筑占地。默认只读取模式标识，额外传入 `--match-info` 可应用公开房间选项和动态科技规则。当基础文件名为 `rulesmd.ini` 时，启动时还会读取同目录可用的 `MPMeatMD.ini`、`MPNavalMD.ini` 和 `MPMWMD.ini` 的科技等级和前置。仅在对应的原版模式中采用它们，显式规则层、地图覆盖和本局公开字段依次优先。缺少文件或未发布模式时，只能使用已有规则。敌方生产资格由公开信息估计，己方动作仍须通过本步合法性检查。

见[建筑估值与提前出击](research/rules/BREACH.md)。`--ablate technology` 关闭动态科技链加分，`--ablate opportunity` 关闭集结前的短程出击。两者都是局部开关，不能复原旧版的全部权重。使用 `--record-economy` 和 `--diagnostics` 可查看 technology 数组中的建筑代码、坐标、额外加分和加分后价值，以及 skills 中的出击、目标掉血、打断事件。

## 步兵海、机械化对手与持久战

以下模块默认启用，各自可用 `--ablate 名称` 单独关闭。它们只读取公开房间信息、当步观测和本席历史，不识别出生编号或对手程序。按地图名称分支的只有 `map-book`，见“按地图开局”。

| 开关 | 作用 |
| --- | --- |
| `seat-belief` `live-survey` | 用贝叶斯假设估计对方出生点，侦察过的空地降低对应假设的概率 |
| `style-belief` `crowd-memory` | 按已见兵种和阵亡记录更新对手风格与剩余步兵数，失视的步兵不会立即归零 |
| `first-wave` `storm` `wave-reach` | 开局资金换成一批基础步兵。按平方律逐个累计战力，判断出发、续战和撤回，路程过远时不出兵 |
| `adaptive-opponent` | 首波、矿车和海战根据当局侦察决定。关闭后恢复这三处原有的托管身份与国家判断 |
| `early-response` | 在 `adaptive-opponent` 下，用近期看到的编队和生产区补足慢速增兵估计。关闭时继续记录行为，停用快速决策 |
| `engine-storm` | 侦察证据充分、守军薄弱时允许远征。用步兵净增速和行军时间估算抵达时的增援 |
| `mass-defense` `firing-line` `rush-sentries` `rush-bunkers` | 受步兵海攻击时集中列队，哨戒炮与有人驻守的战斗碉堡交替建造 |
| `hostile-bunkers` | 敌方战斗碉堡按满员估算火力，不再视为无害建筑 |
| `crowd-specialist` `specialist-insurance` | 各国的反步兵单位。伊拉克用辐射工兵，盟军用海豹部队，古巴和利比亚用自爆单位，尤里用病毒狙击手。提前购买的程度由突袭概率决定 |
| `commando-ride` `eruption` `rad-hunt` `harvester-crush` | 特种兵搭乘步兵战车、辐射工兵展开、追击步兵群、矿车碾压 |
| `armor-gap` `shock-troops` `packed-factory` | 装甲落后时暂缓扩张并补磁暴步兵。堵在厂内的车辆不计入可用兵力 |
| `two-lines` `live-lanes` | 开局后按已知地形预算多条路线。按兰彻斯特模型搜索能守住正面且足以击败守军的快速分队，要求预计存活火力能在 450 帧内拆除目标。无已知建筑时暂缓分兵 |
| `line-assault` `riposte` | 胜算明确时解除对峙，转入反攻 |
| `industry` `engine-workers` `cash-in` | 确认对方守备薄弱且本土安全时，争取发展到六矿车、三矿场。载矿七成五以上的矿车遇险时先进最近的安全矿场卸货 |
| `queue-focus` | 资金不足时集中完成最有用的一项，其余队列暂停 |
| `site-plan` | 建筑落位，见下节 |
| `open-doors` | 兵营南侧的出口不被后续建筑围死 |
| `liquidate` | 开局之后连续 4800 帧收入不足 1500 时视为矿脉枯竭：出售多余的矿场、实验室、第二座战车工厂和雷达，只再购买战斗单位 |
| `no-airstrike` | 不购买鲍里斯等会呼叫空袭的单位。空袭飞机可能处于“满弹且装填中”的状态，裁判会因此判该局无效 |

`economy.industry_miners` 与 `economy.industry_refineries` 给出增长目标，默认 8 辆矿车和 4 座矿场。实际增速仍受 `growth-parity` 约束，在野战兵力不足时不会提前达到。

### 观察与消融

侦察兵同时看见敌方建造场和兵营或重工时开始采样。每满 256 帧更新一次步兵净增速，诊断字段 `recruits1024` 表示每 1024 帧的估算增量。零表示未观测到净增长，空值表示证据不足。失去视野、更换建造场或两次观测相隔超过 96 帧时重新采样。该数值会受到增援进出视野的影响。首波按直线距离和步兵速度推算援军，最多外推 3072 帧。

比较相同地图、席位和种子时，`--ablate adaptive-opponent` 可单独恢复旧版对手判断，`--ablate two-lines` 可关闭整个分兵模块。要比较新旧分兵算法，使用改动前的冻结版本，不能用关闭整个模块代替。合成测试可从本目录用 `cargo test --locked --offline -p ares-bot raid_` 和 `cargo test --locked --offline -p ares-bot economy::engine` 复现。

快速识别逐个玩家记录当帧可见的编队、近身威胁和经济规模，保留 `inference.owners[].behavior` 的并发信号。普通编队需持续观察 64 帧，明显威胁立即生效，失去接触最多保留 128 帧。观察中断超过 64 帧即重新计时。判断防守薄弱时，须连续 160 帧看见同一生产点及附近另一座相关建筑，丢失视野立即撤销。只有靠近已知敌方基地且没有已知重兵或炮位的观察点可支持提前发兵或加快扩张。

若当前观察到 6 至 9 名步兵，且最多两人离同一座可见兵营超过 8 格，记录 `staged`。远方集结仍计入敌军人数，暂不单凭这组证据为特种兵提前花钱。近身接触、十人以上的大部队、失去兵营视野或观察截断都会取消这项豁免。

确认唯一对手已有两处以上对地火力点时，快速响应释放专为首波预留的生产资金。依赖首波集结状态的造炮和驻防限制随之放宽。反人海生产和已经集结部队的出发判断沿用原有条件。火力点记忆消失后恢复普通判断。使用现有 `early-response`、`first-wave` 和 `--response-from` 复验。

诊断字段 `response` 是当前偏好。压力下暂缓首波（`hold`），针对集群步兵提前为特种兵和矿厂留钱（`anti-foot`），针对装甲停止攒首波（`anti-armor`）。已确认守备薄弱时，根据扩张迹象选择提前出击（`probe`）或增加工人（`grow`）。原有资源、距离、战力和任务检查仍可否决这些意图。没有明确证据或无法确认唯一对手时回到原决策（`unknown`）。消融可单独使用 `--ablate early-response`，配对、反例筛选及自博弈见[离线复验](research/verification/README.md#行为响应的配对复验)。

### 国家差异与调参

国家特色单位来自 `knowledge::COUNTRY_SIGNATURES`，可用性以本步生产菜单和规则为准。德、俄专属战车沿用 `procurement` 的同一份报价、排队耗时和可见敌军交换评估。存在完整交换样本时，只有当前主力排序第一的专属战车可获得加购优先级。若没有可比样本，仍使用原有数量、资金和威胁条件。加购不影响紧急防卫请求。复验时对比诊断 `procurement` 中的 `targets`、`benefit`、`frames` 与实际订单。停用整个采购模块会同时改变其他兵种的选择，单独比较此改动应使用冻结对照。

尤里的部署矿场参与首矿和重工解锁，矿场自带工人，不增加普通矿车的双车位需求。普通矿车卸货仍须有合法卸货口。盟军步兵因同格重叠丢失跟踪后，只有确认已部署、空闲、附近无威胁且动作合法才可收起，复用原有姿态任务与指令仲裁。这几项调整没有新增国家权重、生产队列或调参开关。

### 建筑落位

`site-plan` 先按用途给建筑分类，再结合地面通路和对方方向评分。矿场按卸矿口到未占用矿区的步行距离选址。兵营位于基地车与防线之间，重工留在前沿之后并保留车门前的空地和通往隘口的道路。电厂、雷达和实验室放在后侧，电厂优先填补边角。火炮和碉堡立在基地与隘口之间的道路旁，间距以火力重叠为准。防空建筑优先覆盖尚未受保护的贵重建筑。任何建筑都不能把周边空地隔断，也不留只容一车的窄缝。纵深用双方之间的步行距离计算，因此悬崖和水面按绕行距离计价。对方位置尚不确定时降低纵深权重，基地保持紧凑。

## 按地图开局

`map-book` 查阅 `crates/cli/src/playbook.rs` 中的开局手册。只有公开的地图文件名与手册一致时才采用专用开局，其他地图一律沿用通用开局。手册只记录人类玩家赛前就知道的地形常识，即展开位置、争夺中的矿区和油井，不含对手信息。

| 地图 | 专用开局 |
| --- | --- |
| 冰天雪地 `XMP32S8` | 中路宝石矿是全图最大的资源。有初始部队时基地车开局直接前往中路。没有初始部队时先在原地展开，战车工厂投产后由坦克护送基地车前往中路 |
| 海啸 `XTSUNAMI`、阿拉斯加 `XMP21S2`、深海 `XMP10S4` | 基地车先移动几格再展开，使船厂一开始就有合法水面 |
| 海啸 `XTSUNAMI`、万福玛利亚 `XHAILMARY`、沙丘一角 `PCOFDUNE` | 手册列出每个出生点附近的两座油井（`oil-page`）。军犬先去探明，工程师随后占领，一座油井立即返还两倍的工程师造价 |
| 阿拉斯加 `XMP21S2`、深海 `XMP10S4` | 手册列出无人小岛上的油井（`sea-oil`）。海豚控制水面后，一艘登陆艇载工程师依次占领，工程师无法走到登陆艇旁时由登陆艇上岸接人。海啸无人出生点的油井同样由登陆艇占领。本岛矿脉约三万帧时耗尽，油井是此后的主要收入 |

`--ablate map-book` 恢复通用开局。

## 岛屿与海战

双方基地被水面隔开时启用，海战模式与标准对战共用。开关如下，均可单独关闭。

| 开关 | 作用 |
| --- | --- |
| `sea-land` `sea-chain` | 识别岛屿出生点，按电厂、矿场、兵营、重工、船厂、雷达、实验室的顺序直奔海豚。本岛矿量决定矿车和矿场的上限 |
| `dolphins` `sea-pack` | 海豚为主力，数量按平方律压过已见的敌舰。舰队整体进退，平时守在本岛滩头，登陆时开路 |
| `robot-tanks` `sea-landing` `sea-forming` | 遥控坦克成队渡海，在敌岸外集合后一起上岸。先打每千帧造成损失最多的目标 |
| `robot-crush` `sea-commandos` | 遥控坦克碾压步兵。海豹部队游泳随队登陆，逐一射杀步兵并用炸药拆除建筑，有炮塔掩护的建筑留给坦克 |
| `robot-rush` `seal-raid` | 确认对岸守军薄弱，未见舰船、地面火炮和重装大兵时，可以推迟船厂和实验室，以七辆遥控坦克和海豹部队抢先登陆 |
| `dolphin-ram` `dolphin-depth` | 海豚先集合再开火，遇到静止的潜艇时贴近一格，声波停留更久，伤害约为远距离的两到三倍。只有潜艇、驱逐舰、乌贼和海豚能打到潜航的海豚，其他舰船只按四分之一火力估算 |
| `robot-guard` | 分工迎敌。水面舰船由遥控坦克迎击，无需实验室，六百资金的一辆可与一艘驱逐舰相抵。水下单位由海豚负责 |
| `divers-first` `pack-muster` `ship-repair` | 发现潜艇后海豚优先于其他采购，未完工六成的大型舰船取消并全额退款。兵力不足时舰队在船厂旁集结，受伤的船轮流进船厂修理 |
| `siege-first` | 无畏级战舰和航空母舰进入己方建筑二十八格内即成为海豚和遥控坦克的首要目标，同时增购神盾巡洋舰和爱国者拦截导弹。一艘无畏级可在六千帧内拆光基地 |
| `sea-blockade` | 六只以上海豚取得优势后封锁敌方船厂，逐一击沉出厂舰船并拆毁船厂。基地受炮击、敌方登陆艇逼近或己方登陆时返航 |
| `deck-shore` | 航空母舰与岸上火力保持十四格以上，在原地派机攻击射程内的目标，不再驶近岸边 |
| `spare-control` | 遭到远程炮击且已有四辆遥控坦克时，补建第二座控制中心。唯一一座被毁会使全部遥控坦克停机 |
| `sea-miners` | 战车工厂投产后先补第三辆矿车，实验室建成后补足到本岛矿量能养活的数量 |
| `fort-siege` | 对岸固定火力达到五座，或观察到重装大兵配合地面火炮时，先攒三艘航空母舰从二十五格外轰击，不再抢滩 |
| `jet-hunt` | 标准对战中，敌方无畏舰或航母炮击本岛时，火箭飞行兵直接攻击它们 |
| `sea-search` `sea-eye` | 敌方基地已空而比赛未结束时分头搜索未探明的水陆。间谍卫星提供全图视野 |
| `sea-decks` `shore-cannon` `sea-storm` | 航母远程压制，法国巨炮守岸。标准对战允许超级武器时建造天气控制器 |
| `full-sites` | 协商 `placeable-v1`，使用裁判给出的全部合法落位。船厂需要它才能找到水面 |

## 开发入口

- [工程约束](AGENTS.md) 给出依赖边界、测试门槛和提交流程。
- [架构设计](ARCHITECTURE.md) 说明模块契约、两种知识来源、技能生命周期、搜索与执行。
- [开发计划](PLAN.md) 按阶段列出交付物、验收方法和延期条件。
- [能力验收](CAPABILITIES.md) 区分合成测试、引擎触发、效果与独立收益。
- [对手比较](research/verification/COMMANDERS.md) 区分经典脚本、新版冷酷、官方 VERA AI 和 Vanguard 各种执行环境。
- [离线调参](research/verification/OFFLINE.md) 说明多地图、十国、双方出生点、黑幕与独立留出的实验入口。`--describe` 打印参数注册表，`--params FILE` 传入整份参数，`--tune` 按注册表名单个覆盖。
- [地图解析和十国四图对照](research/rules/ATLAS.md) 提供普通与主办方静态模式的独立验收。可选 `--metrics NEW_FILE` 写本席观测摘要至新文件，仅在非排名实验中使用。
- [策略覆盖表](research/human/COVERAGE.md) 按证据区分已观察、部分接入、待实现和受限。
- [游戏规则研究](research/rules/) 和 [玩家知识调查](research/human/) 分开维护。两者都不会在构建或每步决策时自动运行。
- [验证入口与反例](research/verification/README.md) 记录独立数值对照、模拟层复核与真实裁判现金曲线实验，包含可复现命令及未通过项。
- [公开进程协议](../../../docs/bot-protocol.md) 与 [机器可读消息定义](../../../protocol/messages.toml) 是传输层依据。现有可信 exe 入口仅供非排名自测。不要把此程序登记为正式 C++ 参赛者。

项目的最小反馈循环是 `cargo test --locked -p ares-tasks --lib regroup`。它只需要标准库、合成状态和测试工具链。

## 可选的 Windows 裁判烟测

先构建 fast 版。以下命令从仓库根目录运行，需要已有 RA Arena、VERA 主机和本机正版资源。按本机布局调整主机路径，仅对已审核的本机程序启用可信执行。构建目标目录不同于默认位置时，请相应调整配置副本中的可执行文件路径。

```powershell
$output = "runs/ares-m0-$(Get-Date -Format yyyyMMdd-HHmmss)"
& dotnet/Arena/bin/Release/net8.0/RaArena.exe run --config sparring/rust/ares/scenarios/wait-win.json --game runtime/yr --vera-host target/release/ra-arena-vera.exe --out $output --allow-exe-bots
Get-Content "$output/results.jsonl" | ConvertFrom-Json | Select-Object status,reason,frames,decisions,faults,ordersSent
```

同一程序以 --wait 分两席独立启动，目标为 160 帧、10 次决策、双方零令、无故障。仅当 reason 为 `maxFrames reached` 时，timeout 属于预期结束。该配置不计排名。将配置替换为 `sparring/rust/ares/scenarios/first-match-win.json` 并使用新输出目录，可跑普通模式伊拉克对美国冷酷 AI。文件名中的 win 指 Windows 平台。检查 nativeBrutalVerified、faults 与 winner。
