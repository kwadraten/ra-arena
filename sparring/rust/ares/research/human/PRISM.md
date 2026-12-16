# RA Arena · Ares 光棱出现前的开局与接敌验证

本页提出可复核实验。玩家经验、配置静态计算、引擎行为和对局采样分别标注。所有外部资料只作短述和链接，不转载图文、视频或论坛帖子。没有把对手输出、实局样本或历史时刻接入运行时。

## 为什么要把预警放在双重工

原版 YR 的 SREF.Prerequisite 为 GAWEAP,GATECH。玩家的生产顺序不能直接套到当前主机的内置 AI。

1. research/verification/league.py 将 native-brutal 映射到 hard。engines/vera/host/src/launch.rs 的 planned_session 把内置 AI 放进 previous_vera_slots。
2. third_party/vera20k/src/sim/scenario_bootstrap/launch_houses.rs 的 slot.previous_vera 会调用 keep_team_ai。house_state.rs 中这个函数清除 commander。uses_player_rules 取人类控制或符合策略的 commander。
3. sim/production/can_build.rs 在非 Ares 扩展的原版规则、通过前置状态分类且不使用玩家规则时，可在 owns_prerequisites 前返回 Yes。实际工厂、武器生成和攻击命令仍需其余系统处理。这里的引擎 Ares 扩展与同名 Rust 陪练是不同概念。不要推断所有电脑有无限资金，或每个内置版本都能绕过所有前置。
4. 验证时读取下方 early_two、lead 和 prism_before_lab_or_lab_unseen。若敌方同一玩家有两个可见的盟军重工，且彼此出现间隔短、己方尚在早期作战，提前预备针对光棱的机动队。看到第三重工后，若阵型不足以穿过护卫则转护矿和拦截。出现 SREF 后按当前合法目标与路线处理。未出现、观测消失或预估方向不对时释放，保留原开局。多人地图不能把不同玩家各一座厂合并成预警。离线脚本的 visible 旧格式缺 owner，仅供 1v1。
5. 反例包括慢局后期二厂、盟军藏厂、地图送单位、箱子产车、跨阵营造车。没有看到高科不能否定威胁，也不能凭看到二厂断言敌方下一辆必为光棱。用独立地图和种子测提前量、误报率、首波存量、伤亡与最终胜负。勿用对手名或固定出生格判断。

## 玩家经验如何落到候选

| 编号和资料 | 在当前游戏中可试的做法 | 需要否决的情况 |
|---|---|---|
| P01 [CnCNet YR 苏军开局](https://forums.cncnet.org/topic/12733-what-is-the-build-order-for-soviets-in-red-alert-2-yuris-revenge/)、[XWIS 分图苏军开局](https://xwis.net/forums/index.php/topic/151062-soviet-build-orders-by-pizzaguru/page-1)、[中文 1v1 开局](https://www.xcxzq.com/ra2tool/blog/red-alert-2-1v1-openings) | 初始候选为电、兵、矿、重工。安全时重工先补矿车，短接敌距离时先主战车。用首波兵力、矿车往返和进账估计何时开第二矿。 | 地图、起始金和规则不同，不能照搬固定几个矿车或固定卖矿时点。对面已经能压矿时多补矿车可能更差。 |
| P02 [开局工程师与油井的玩家争论](https://forums.cncnet.org/topic/7242-game-terms-meaning-quick-glossary/)、[XWIS 工程师与侦察犬分工](https://xwis.net/forums/index.php/topic/151062-soviet-build-orders-by-pizzaguru/page-1) | 首个安全中立油井给最近可达工程师，第二人比较另一中立油、机场与敌产能。对照首两人都深入敌后的策略。若有运输保障或对方建筑已近身可抢，保留立即占领。 | 社区房规可能不允许击杀工程师。高风险狗战、入口堵塞、重复认领同一油井都需换目标。敌油没有首占补贴。 |
| P03 [XWIS 伊拉克应对光棱、幻影、飞兵混编的讨论](https://xwis.net/forums/index.php/topic/182626-how-do-you-defeat-prism-tank-mirage-rocketeers-and-missile-launcher-combo/)、[中文 YR 对冷酷美国案例](https://zhidao.baidu.com/question/582194807.html?qbl=relate_question_6) | 玩家组合辐射兵与犀牛。先观察步兵屏障与战车分离，再在无友军、矿路和待进驻工程师的区域处理护卫，机动犀牛从另一方向靠近孤立光棱。 | 不能让辐射兵原地硬扛射程优势。无可靠部署许可、友军进入、己方地面队无法接近或对方防空之外仍有飞兵时取消或换点。 |
| P04 [Neoseeker 原版 RA2 玩家 FAQ](https://www.neoseeker.com/command-conquer-red-alert-2/faqs/28539-red-alert-2-f.html)、[XWIS 飞机价值与反例讨论](https://xwis.net/forums/index.php/topic/173367-ra2-book-of-knowledge/page-2) | 盟军以飞兵或入侵者对付光棱。法国与美国可比较一架短程出击和先多一批灰熊。对可见、远离防空、已离开本阵的光棱，衡量航路暴露与返航余量。 | 原版 RA2 玩家结论迁移到 YR 要重查 GGI、FV、盖特及机场容量。仅目标点附近安全不代表航路安全。不能凭一次发令算击杀。 |
| P05 [中文尤里对幻影与光棱的攻略](https://oglink.cn/play/red-alert-2-yuris-revenge-mirage-prism-counter-guide)、[磁电和控制接力](https://oglink.cn/play/red-alert-2-yuris-revenge-magnetron-mind-control-guide) | 尤里可用磁电先打断孤立光棱，再交给有效范围内的控制单位，或由狂风从侧翼补位。后者资料同站，不能算两份独立实证。 | TELE 的牵引不能按 5000 直接伤害算。目标在最小射程内、已被控制、无接力单位、己方支援脱节时不要强行执行。 |
| P06 [PTT YR 冷酷与驻房经验](https://www.ptt.cc/bbs/Old-Games/M.1307110690.A.37F.html)、[玩家对冷酷矿源枯竭的复盘](https://www.reddit.com/r/redalert2/comments/1s03fcn/how_to_beat_brutal_enemy/) | 有初始部队且存在可驻建筑时尝试在矿路附近建立支援，诱使敌前锋与后排脱节。无初始兵力则先造基础兵力，按采矿收益调整阵地。 | 玩家速胜案例有指定近邻、初始部队和特定地图。不能将用时移植到零初始兵力开局。光棱本身对建筑伤害高，不宜把整队留在射程内民房。 |
| P07 [RA2 手册间谍与警犬](https://images.wikia.com/cnc/images/b/b5/Red_Alert_2_-_English.pdf#page=17)、[XWIS 埃及之旅防间谍经验](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/) | 检查首犬是否仍可看守电厂入口，记录在岗覆盖与被调离时间。有发电建筑而总产电突降为零时，先查本方护盾和可见渗透线索，与真实耗电过载分开处理。 | 产电归零不能归因到具体间谍。现有发电设施消失或受损、护盾停电、公开资料缺失时，对照正常补电和延迟补电。 |

## 原版配置与近似边界

静态对照用本地 ini/rulesmd.ini，只识别本表所需原版键。正式策略应使用实际模式、地图覆盖后的规则和当前候选。武器伤害按普通未升星、无额外加成、无维修、忽略距离衰减和附加伤害的直接命中计算。hit_bounds 分别假设原始乘积向上和向下取整，每次命中目标相同。此处没有给出击杀概率、保证齐射或引擎取整定论。

| 关系 | 规则推导 | 微操检验 |
|---|---|---|
| 光棱攻击 | SREF 的 Primary 是注释，实际 Weapon1=Comet，武器射程 10、ROF 100。主束对重甲 50，对木甲建筑 200，对轻甲 75。LargeCometP 还引用 CometFragment，ShrapnelCount=5。 | 近身地面小队分两侧，比较集中挤在一处与留间距的受损人数和有效射击数。碎片数不能直接换算成五个满伤害副目标。 |
| 反光棱 | SREF 150 轻甲、速度 4。犀牛 90×75% 名义需要 3 次命中，灰熊和狂风 65×75% 各需 4 次。灰熊和狂风射程 5、犀牛 5.75。 | 转火前先估到射程的时间。接近期间主力还要挨护卫攻击；只有已经形成短程交战或明确能追上时，按剩余血量分配发数。反例为少量车穿过部署重装兵追逐远方光棱。 |
| 盟军短程空袭 | ORCA 的 Maverick=150，BEAG 的 Maverick2=200，ORCAAP 对轻甲均为 100%。前者恰好等于普通满血光棱，后者有余量。 | 落点偏差、移动、升级和防空均可能改变结果。对照全图防空数与航路实际威胁两种判断。 |
| 尤里控制链 | MagneticBeam 射程 12，最小射程 3，LocomotorBeam 是位移效果。YURI 初始 MindControl 射程 7，正面走入容易先受击。 | 每个阶段分别看实际位置变化、目标从敌方消失及己方同型号是否出现，不能把消失等同捕获。 |
| 拆产能 | 普通主束理论上 5 发拆 GAWEAP，3 发拆 GATECH。对遵循玩家前置且无冗余的生产链，这两种目标价值可能不同。 | 多厂场景先算还有几座可工作、剩余目标产能是否改变。若只能让其中一座轻伤，立即转向可处理的机动威胁或受保护的回矿点，避免反复追逐不可达建筑。 |
| 油井 | CAOILD 的启动资金为 1000，正常每 100 帧 20，普通工程师成本 500。sim/credit_income.rs 的 stock 转移检查原 owner 为 multiplay_passive。夺敌油无第二次启动金，单看自身新增收入需要 25 次支付才抵一人，按完整周期折算约 2500 帧。 | 已有计时相位、停产、失守、阻断敌方收入都会改变净值。oil_observations 只给上个采样的公开归属及当前现金净变动，不能用总余额变化精确计算某一笔收入。 |

## 复核步骤

从仓库根运行，输出只到标准输出。每局一行，按输入顺序汇总。参照 [REVIEW.md](REVIEW.md) 的日志契约。代码只读 Ares 自己的公开诊断、同局 summary 的少量赛制字段和显式传入的配置，不使用回放、敌方程序或其他选手日志。禁止将结果读入比赛决策。

```powershell
$h = 'sparring/rust/ares/research/human'
python -B -m unittest discover -s $h -p 'test_prism.py'
python -B "$h/check_prism.py" --rules ini/rulesmd.ini
python -B "$h/check_prism.py" runs/ares-rescue-a runs/ares-calibrate-a runs/ares-forecast-a runs/ares-entrants-main-a
```

- first 是实际采样时刻。每 256 帧的 visible 只计显式敌方，无法看到两个快照之间出现后消失的实体。lead 等于首次光棱减首次两厂或三厂的帧号，空值表示证据不完整，负数也是有效反例。early_two 在本分析取 6400 帧为探索性分界，不是开局硬规则。选手批次可能有不同迷雾、超武、座位、对手国家和版本，不可汇总为独立胜率样本。
- milestones 给 3200、4800、6400 帧的余额、油井数、基础坦克数。pre_oil_claims 是首油之前的任务申请次数，不代表死亡人数或确认占领数。low_cash_before_6500 是余额低于 100 的拍数乘 16。优先成对比较阵营、地图、席位一致的样本，再用单变量试验排除版本差异。
- early_targets 统计 6300～8400 帧普通基础坦克发出的 attack 指令。early_gaweap_attacks 统计所有战斗单位截至 10240 的对厂指令。early_gaweap_min_hp 为同期可见敌方盟军重工最低显示血量。first_record_low_factory_hp 追踪全局敌方所有重工的最低显示值创下新低的时刻，不能拼成同一建筑的连续血条。不要用发令次数代替命中或消灭数。
- zero_output 在有负载、至少一座正发电资产且实际总产电为零时起算。仅在恢复发电时给持续时间。shield 为同拍或前一拍曾提交主动护盾，dogs 为起始采样自有两种犬的总数。SpyPowerBlackout 和 ForceShieldBlackoutDuration 在原版均为 1000 帧，16 帧采样下相近的 992/1008 帧停电不能区分原因。没有 ledger 的批次在这两项均输出 null。
- 原生行为可用已有 VERA20K 测试二进制独立复查。按 [REVIEW.md](REVIEW.md) 设置零售目录和两项 require 后执行以下过滤。应有 5 个用例，覆盖 Comet 弹片产生、磁电牵引、间谍进入和断电。名称中 prism_tests 多为光棱塔，不能代替光棱坦克。

```powershell
& $simTestExe --include-ignored --test-threads 1 retail_comet_ retail_magnetron_pulls_a_tank_beside_itself_and_lets_go a_spy_sent_into_an_enemy_power_plant_blacks_it_out a_computer_spy_attacking_a_power_plant_goes_in
```

优先配对试验顺序为首名工程师的目的地、早期二厂预警、对光棱的接敌分组、守电厂与停电期间生产安排。每次只动一项。分开记开局进账、首轮目标射击后血量变化、第二轮可用主力与工厂数、实际胜负、超时和无效局，保留先占油仍败、造飞机仍败、高科不可见仍有光棱等反例。
