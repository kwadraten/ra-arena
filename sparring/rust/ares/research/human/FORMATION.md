# RA Arena · 队形、拉扯、集火与建筑卡位

这里的“展开”是给移动中的游戏单位分配不同目标格，与单个对象的 deploy 命令分开。以下 F01–F14 延续[玩家调查](README.md)和[九项专项复核](VALIDATION.md)，均为候选技能。**程序已经验证了部分几何、预算和引擎机制，尚未实测这些技能能否提高实际胜率。**

## 公开资料和可证伪假设

玩家资料以 RA2 原版及 RA2/YR 社区讨论为主，未逐一确认补丁。兰博电竞的部分页面通过搜索索引正文核对，独立页面可能要求客户端渲染。下列归纳与试验设计不复刻原文图片或游戏录像。原作版权归各作者；未取得再发布许可。技术实现必须以 RA Arena 当局的规则及动作资格为准。

| ID | 玩家来源与候选 | 如何验证与拒绝 |
|---|---|---|
| F01 | [分段操作](https://ra2.com/information/1244047378080710656)、[长途队形](https://ra2.com/information/982894421165072384)。长距离移动分段，队尾暂未到达时给等待设上限。 | 对比直达、全员等齐和有界等待。测第一人、半数、最后一人到位帧。目标提前消失或任务有硬截止时，等待也可能亏损。 |
| F02 | [进阶操作](https://ra2.com/information/1204646512489992192)、[CnCNet 站位讨论](https://forums.cncnet.org/topic/4449-unit-control-in-battles)。临近接触时比较纵列、横向多槽和紧凑双排。 | 比较同一时间窗真正能参与的单位数、转向成本和迁移时间。若计入换位后参与率下降，保留原位方案。 |
| F03 | [坡口和桥口练习](https://xcxzq.com/ra2tool/blog/red-alert-2-tank-control)。窄处收拢，离开后才恢复宽队形。 | 单格口、开放平地、出口被动态占用各一组。越界、重复槽、不可达槽必须拒绝。离开窄口后检查能否恢复。 |
| F04 | [编队与拉扯](https://xcxzq.com/ra2tool/blog/red-alert-2-micro-waypoints)、[辅助单位的机动性](https://ra2.com/information/985756281000816640)。混合速度时按抵达时间分组。 | 同速时不应产生额外等待。落后单位不可达或被独立任务占用时，不能拖住全队。 |
| F05 | [坦克操作与经济发展](https://www.uc129.com/zhanshu/1.006/11753.html)。频繁改令可能抵消走位价值。 | 在候选分数接近时保留当前意图，扩大分差或当前位置失效时重新规划。统计方向翻转及实际位移，强制中断应绕过滞回。 |
| F06 | [控制讨论](https://forums.cncnet.org/topic/4449-unit-control-in-battles)。拉扯的收益可能来自保持行动资格，而非缩短原生冷却。 | 同一初态分别等待、频繁重发与短距位移，逐帧核对事件。继承 [H05 的采样边界](VALIDATION.md)，不可将 16 帧决策间隔当作原生动作周期。 |
| F07 | [大团集火浪费](https://ra2.com/information/980308964988170240)、[小组集火与数量](https://xcxzq.com/ra2tool/blog/red-alert-2-tank-control)。按预计同轮结算的剩余 HP 预留额度，保留集火、均分和多种预留顺序。 | 测同轮有效点数、溢出、归零对象数，按到达帧分桶，记录目标中途离场和未兑现预留。高 HP 单一目标是反例。 |
| F08 | [玩家对攻击移动的疑问](https://forums.cncnet.org/topic/11590-attack-move-not-working/)、[手动与自动控制差异](https://ra2.com/information/980308964988170240)。保留自动选择作为对照。 | 将点对象、点地格、维持旧任务分组比较。单看下单成功无法知道实际选中了哪个对象。协议没有本步资格时应退回合法保底。 |
| F09 | [通道与出口](https://www.hongjing.cc/ra2-base-building-87.html)。为重工出厂格及通向集结格的路径预留空间。 | 只检查建筑可落地会漏掉建成后封口。对比建筑放下前后出口可达性和连续三次交付帧，拒绝永久断路。 |
| F10 | [矿线摆位](https://ra2.com/information/1204620360165691392)、[送矿](https://ra2.com/information/1239758723013574656)。建筑布局要比较完整采运循环。 | 将相同矿距的布局按绕行和对接排队分组。盟军回程与苏联双程分开计；静态路径长度不能代替实际周转。 |
| F11 | [建筑延伸讨论](https://ra2.com/information/1204623893527072768)。玩家的固定格数口诀只用于提出候选。 | 改变基础占地、Adjacent、BaseNormal、盟友扩建选项，分别测相邻、远离和不可提供延伸的已建物。未收到 place 候选不等同永久非法。 |
| F12 | [通道复核](https://www.hongjing.cc/ra2-base-building-87.html)、[平台关于卡位的版本提醒](https://ra2.com/information/1009349038690541568)。只处理己方通道保留和脱困，排除利用异常行为堵厂。 | 测临时占位、出口被封与解除。目的格有冲突时先更换本组槽位，失败时保留原任务并重新找路，禁止无期限覆盖其余单位命令。 |
| F13 | [韩国双机场经验，FAQ 第 16 页](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c#page=16)。按生产机场分别检查机位。 | 比较一厂已满另一厂空闲与两厂都满；记录实际生产归属、出生位置和下一轮可用帧。不要假定机位全局共享。 |
| F14 | [地堡承伤说法](https://ra2.com/information/985756281000816640)。将地堡邻接格当作独立站位候选。 | 对照无地堡、在两对象之间、偏置地堡三组并交叉自动与手动选择，记录实际承伤者。仅有站位或射程测试不足以证实游戏格挡。 |

## 已运行的合成对照

在仓库根目录运行，Python 3.11+，无依赖、不读取真人录像、不访问引擎。

```powershell
python -B sparring/rust/ares/research/human/check_formation.py
```

[脚本](check_formation.py)的八组测试通过。覆盖期望表、等待上限和非法输入、方向滞回、重复或非法槽位、左右镜像、预算守恒、HP 顺序反例和路径恢复。预算检查枚举 125 组 HP 与 9 个额度，共 1125 个组合。下面的帧、距离和点数都是合成量，不是原版游戏数值。

| 对照 | 已测结果 | 实现启发及局限 |
|---|---|---|
| F01、F04 | 四个角色的抵达步为 4、4、8、8。立即释放时 2 个到位，有界等待 4 步后 4 个到位。若尾员要 100 步、等待上限 3，则第 7 步仍放行。 | 候选报告到位数和损失时间。不能把全员到齐视为无条件最优。 |
| F02、F03 | 13×9 空盘，同一前缘，6 个槽位到三个目标格中至少一个的直线距离不超过 5 的计数依次为纵列 2、横排 6、双排 6。加入一格瓶颈后纵列仍为 2，另两种因占用墙格被拒绝。 | 只校验槽位与距离。未模拟寻路到位时间、遮挡、转向或真实射程。不能据此认定横排永远更强。 |
| F05 | 在分差序列 1、−1、2、−2、1、−5 中，零阈值翻转 5 次，严格超过 2 才翻转时仅 1 次。若分差持续正负 3，仍每次切换。 | 滞回只减少小幅抖动，不能防止大幅误判，应另记威胁变化、过期和任务抢占。 |
| F07 | 同轮六笔各 50 点，HP 为 60、100、140。全给首个对象，1 个归零、有效 60、溢出 240；均分与顺序预留均为 2 个归零、有效 260、溢出 40。 | 预留没有严格支配均分。若 HP 全为 300，集中可使 1 个归零，均分为 0 个。 |
| F07 反例 | HP 为 220、50、50 时，顺序预留分配 5、1、0，有效 270；改成 4、1、1，有效 300。两者都使 2 个归零。 | 按目标固定遍历也会过量。测试单位价值、不同到达时刻、预计修复与动作资格时需另建模型。 |
| F09、F10、F12 | 四邻接格图中从 (1,4) 到 (11,4) 原需 10 步。开放场地堵中间格变 12，单通道堵同一格不可达，换到边缘仍为 10。 | 只用来拒绝明显布局回归。VERA20K 的移动域、斜向、桥层和拥堵应由单独验证覆盖。 |

### 给 Rust 调度器的建议

1. 对每个编队保存成员租约、当前槽位、最后确认位置、预计到位帧和最迟等待帧。所谓“展开”是重新分派目标格。临时动作别名只在本步解析。槽位重用优先，同分按稳定 ID 排序。
2. 在同一冻结快照上比较保持、紧凑、宽排和穿越候选。先做可达、重复占用、任务冲突与订单上限检查，再对迁移成本、抵达时差和有效参与数评分。时间预算耗尽时维持已有合法任务。
3. 预计 HP 预留按目标内部 ID 与生效窗口分组。未提交或受拒的动作立即撤销预留。观测为 5% 血量档时，对接近阈值的目标保留不同上下界候选，不让未确认伤害跨窗口无限保留。
4. 建筑落下前，在临时占地上复查工厂出口、矿场对接点、主通道和下一座建筑可用地块。非硬性绕行与生产收益共同评分。提交后必须根据新观测重查，失败不能消耗真实地块。

## 模拟层和原生参考证据

以下在当前编译的 VERA20K 模拟层测试程序上运行，SHA-256 为 `ac83274e4f8189e50e8d03690d10ac2c57f67464a2c594eb315bc847bcc72dd2`。只有读取原生参考向量的测试能支持对应局部原生行为，其他测试使用引擎合成场景。没有启动真人对战或把上述棋盘模型当作 VERA20K 实测。

- [重工出口](../../../../../third_party/vera20k/src/sim/movement/building_coordinate_tests.rs)对照三条原生位置向量。[出口拥堵](../../../../../third_party/vera20k/src/sim/world/techno_ai/factory_unload_tests.rs)使用模拟对象和 16 个种子观察邻近单位收到的移开任务，不能保证任意拥堵都能自己疏通。
- [放置测试](../../../../../third_party/vera20k/src/sim/production/production_placement_tests.rs)验证成品等待、机场自身机位、可提供延伸的建筑基础与盟友条件。[主机候选生成](../../../../../engines/vera/host/src/view.rs)有预算和遍历上限。候选列表并不穷尽合法地格。
- [攻击移动](../../../../../third_party/vera20k/src/sim/world/world_tests/attack_orders_tests.rs)分别验证指定对象和目的地保留。没有测试真实队形收益。[距离查询](../../../../../third_party/vera20k/src/sim/combat/in_range.rs)与[桥层边界](../../../../../third_party/vera20k/src/sim/combat/in_range_cell_tests.rs)使用原生参考向量，后者需要额外零售 INI 夹具。

复验需预编译的可信模拟层测试程序及本机自备资源。路径按本机构建产物调整，在仓库根目录的独立 PowerShell 会话运行。缺少夹具时保留失败或跳过信息，不把提前返回作成功。

```powershell
$sim = 'runtime/ares/engine-check/debug/deps/vera20k_sim-89494a70a5d320b7.exe'
Get-FileHash $sim
$env:RA2_DIR = (Resolve-Path runtime/yr).Path
$env:VERA20K_REQUIRE_RETAIL_ASSETS = '1'
$env:VERA20K_REQUIRE_RETAIL_INI = '1'
& $sim --include-ignored --nocapture --test-threads 2 ra2_war_factory_exit_cell_matches_native_execution a_busy_factory_exit_pushes_its_neighbours_away_from_the_head place_ready_building_requires_base_normal_provider_within_adjacent_range base_normal_false_structures_do_not_extend_build_area build_off_ally_lends_an_eligible_allied_provider_only_while_enabled a_completed_building_waits_in_its_factory_for_placement an_airfield_puts_each_aircraft_it_builds_on_its_own_pad original_fv_cell_range_matches_bridge_states_and_boundaries retained_cell_range_matches_original_geometry_and_query_order an_attack_move_click_on_an_enemy_attacks_it_as_the_mega_target an_attack_move_click_over_an_object_keeps_it_the_mega_destination
```

当前构建首次运行 10 项通过，桥层边界一项因缺少编译时检出目录下的 `third_party/vera20k/ini/rulesmd.ini` 阻塞。主任务在同一构建下提供临时 INI 夹具、保留两项强制校验并单独重跑该项，通过。合计 11 项均获得通过记录。旧版程序同样在缺 INI 时只通过 10 项。两次构建不累加计数。
