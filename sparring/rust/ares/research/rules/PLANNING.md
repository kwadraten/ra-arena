# 原生规划模式的提交范围和派发时序

在 VERA20K 中，YR 的 PlanMgr 维护共享节点和每个单位的路径。旧版 WaypointPathClass、地图 Waypoints、集结点和普通连续点击都不能替代它。以下 API 属于引擎内部集成接口，选手只能使用裁判当步明确提供的动作。

**提交以整席授权范围为单位。** 一次 commit 会处理该范围内所有符合条件的路径。把一次请求解释成“只提交这个工程师”会连带提交其他人在编辑的路径。共享尾节点还可能使未选中的单位收到下一条命令。单独做每单位的逻辑去重无法解决这两个问题。

## 从合法意图到真正派发

1. 先按裁判现有逻辑验证所有本席执行者、目标公开可见性、当前关系、能力和地格许可。只由受信适配层构造普通 Command。客户端不应提供原生记录、内部实体号、帧戳、来源或指令标志。
2. 对照 [规划选择检查](../../../../../third_party/vera20k/src/sim/world/planning.rs#L1975) 使用 Simulation::planning_selection_refusal、planning_selection_check 和 planning_selection_has_capacity。原生选择拒绝 Aircraft、Structure 与未知类别。异质选择在此指原有路径尾成员关系不兼容，与单位型号不同是两件事。要求非空且主动去重。128 为保留计数加上新占用的选择门，删节点及剪枝不一定立即释放计数。不要从当前非空路径数倒算。部分检查由[输入层](../../../../../third_party/vera20k/src/app/input/planning_mode.rs#L562)负责，仅能编码的记录未必满足这些门。
3. 调用 [Simulation::encode_planning_order_record](../../../../../third_party/vera20k/src/sim/world/planning.rs#L817)(owner, &command, clicked_cell) 取得 Option<CommandRecord>。对 Move 和 AttackMove 单独保留已获授权的原始点击格，默认以目的格为辅助目标。入口经 [encode_megamission_record](../../../../../third_party/vera20k/src/sim/world/world_commands/records.rs#L1162) 转换为带规划标记 1 的记录。直接生产、出售、主厂开关等不属于可排队的普通 MegaMission，编码失败不能退化为立即执行。
4. 由正常调度路径接收 CommandEnvelope::new(owner, frame+1, Command::PlanningRecord { record })。另一个实际执行帧再使用 Simulation::encode_plan_commit_record(owner) 同样封装提交。此例对应常规玩家席，额外授权环境还要保存合法发送来源。不要直接应用组件测试里的 apply_command 跳过调度。
5. [同批顺序](../../../../../third_party/vera20k/src/sim/world/planning_tests.rs#L835)由普通事件流和随后执行的暂存 MegaMission 流决定。各流内按该 House 的插入顺序执行。**在同一执行帧里先 append 再 commit 仍会先 commit**，可能先启动旧计划，再留下未提交的新节点。若宿主只允许每 16 帧接收一次新的选手操作，下一次请求需等下一个决策窗。宿主另行延迟内部提交时，须保证完整批次、取消语义、权限复查、失败回执与重演一致。
6. [启动](../../../../../third_party/vera20k/src/sim/world/planning.rs#L3376)由当前生效任务决定。当前 Guard、对格攻击、无目标或格目标的 AreaGuard 允许即时尝试。普通移动、对对象攻击等可能先完成旧任务。已有已提交前缀时不会因为新一次提交就重启。路径已执行中、没有可消费节点或仍停在编辑边界时也不会开始新一段。
7. 开始某段会先消费节点，保留当前记录并设置执行锁，随后[发布](../../../../../third_party/vera20k/src/sim/world/planning.rs#L3607)。master_frame.rs 的发布点把内部标记 2 写入 DoList 前端，按 generated_event_frame 等调度。单速测试中第一帧编辑、第二帧提交、第三帧才取到派发。实局存在时序参数，不能承诺总是固定偏移。内部标记 2 由模拟自动生成，重演时自行再生，不能作为第二条用户输入补发。测试依据见 [master_frame](../../../../../third_party/vera20k/src/sim/world/master_frame.rs#L1138) 和 [网络接收](../../../../../third_party/vera20k/src/sim/world/network_commands.rs#L489)。

## 谁会受影响

- [提交事件 0x2B](../../../../../third_party/vera20k/src/sim/world/planning.rs#L2775)没有单个 actor 参数。普通模式检查单位当下 House，额外控制授权模式先检查 sender、记录 House 与来源，再对允许的 actor 逐一检查。授权范围可能与单个原生 House 的投影不同。不能用编码成功替代入口所有权校验。普通模式下 PlanningAuthority::Stock 的 permits 本身直接返回 true。另见 [命令权限](../../../../../third_party/vera20k/src/sim/world/world_commands/admission.rs#L623) 与 [Arena 对变更所有权的复查](../../../../../third_party/vera20k/src/sim/world/world_commands.rs#L608)。
- [节点共享](../../../../../third_party/vera20k/src/sim/world/planning.rs#L2966)按 House、record.frame_stamp 和完整 XYZ 查找。目标解析优先级为主对象、辅助点击、目的地。相同成员已经在共享节点时可返回 Joined 而不增加节点。不同实体目标只要坐标相同也可能合并。已有尾节点时[追加会扩展到该尾节点所有活成员](../../../../../third_party/vera20k/src/sim/world/planning.rs#L3111)，新记录按成员替换执行者。不同成员后续想在同一地点分叉可能互相污染。授权来源不足以覆盖整个尾组时原生可拒绝整次追加。
- [队形分散](../../../../../third_party/vera20k/src/sim/world/command_schedule.rs#L1646)会按连续记录的使命、目标和目的地 token 分组，涵盖规划标记 1 和 2。原始点击可仍对应共享节点，实际落点可以不同。每个单位分别在进入空闲时推进自己的路径，未见“全员在格上聚齐才放行”的同步门。需要集合后协同行动时，用本席实际到场人数、位置半径、存活数和超时另做判断。
- 每条普通追加路径最多按 16 节点设计。已有环或计数恰好 16 会拒绝追加。尾命令 Enter、Capture、Eaten 后不能再追加。持续型格攻击与格警戒也会封尾。原地 AreaGuard 可能直接拒绝附加。普通对象攻击虽可有下一段，但持续交战时下一段可能长期不启动。无法解析目标的点击也不能当作已加入。
- 循环巡逻会改变行为。若首节点存在可行进攻击成员，[巡逻转换](../../../../../third_party/vera20k/src/sim/world/planning.rs#L3330)将环内共享节点上的 Move 转成 AttackMove。接敌时优先恢复当前行进攻击，再考虑下一段。部分停在本格的悬浮单位和简易部署单位，其[被动索敌例外](../../../../../third_party/vera20k/src/sim/world/techno_ai/target_scan.rs#L752)要求没有剩余规划节点。不能把行进中接敌、被动索敌或巡逻行为套用于全部单位。

## 撤销、失效和可见性

- 节点删除的 [0x2C 编码](../../../../../third_party/vera20k/src/sim/world/planning.rs#L1212)只保存首个成员的目标 token。执行时按实时坐标重新查找节点。同格重叠、目标移动或失效均需验证，不能将其包装为按稳定节点编号精确删除单个单位的一条命令。
- [普通指令覆盖](../../../../../third_party/vera20k/src/sim/world/world_commands.rs#L594)在通过前置准入后，普通 Move、Attack、Capture 等 MegaMission 以及 Stop、Scatter、DeployMcv、ToggleRepair、SellBuilding 等会先分离对应 actor 的规划路径，再进入各自接收器。即使 Stop 随后因系留忽略，路径也可能已消失。正常重复令可能清空剩余计划。沿用当前规划应省略该单位指令。
- 分离某个成员通常不清空其他成员。Simulation::encode_plan_node_delete_record_for_node 针对共享节点，可能影响所有成员。删除节点不等于召回当前指令。分离路径也不保证撤回已经进入队列的内部事件。普通命令能在同一执行窗覆盖此前发布的规划移动，需在后续位置与任务结果上确认。
- [无效引用剪枝](../../../../../third_party/vera20k/src/sim/world/planning.rs#L2653)按目标 token 解析。实体失去视野与实体失效不同。Simulation::planning_paths(owner) 仅投影当前该 House 仍有节点的路径，含 actor_id、cells、editing、loop_start。最后一段已经消费时仍可能执行中，空路径不足以证明完成。对象节点坐标是实时解析的，绝不能把该内部投影原样公开给玩家。仅保留已授权的原始点击意图；目标失去可见性时不外推实际位置、存活或路径剪枝原因。
- 安全集成建议先限制独立批次。已有未提交路径时避免隐式全席 commit；多操作者或跨权限范围无法证明独占时禁用隐式提交。对共享尾上的分叉、循环和跨主体连接单独验证。路径中每条动作与每个可能受影响的成员都必须通过本席合法性校验，不能用一个选择代表整个共享组获权。只发原生支持的已验证动作，不放宽目标准入。在没有针对性对照前不要把“已编码”“已提交”“实际执行”“抵达”和“产生收益”合为一个信号。

## 可复验依据

只读运行已有本地测试程序，SHA256 为 AC83274E4F8189E50E8D03690D10AC2C57F67464A2C594EB315BC847BCC72DD2。sim::world::planning::tests:: 通过 42/42。包含原生 planning_mode.json 的 15 条提交启动条件与 4 组巡逻转换控制。此证据覆盖既有测试构建，未验证新增裁判协议或实战收益。未启用完整对局轨迹。

~~~powershell
$sim=(Get-Item runtime/ares/engine-check/debug/deps/vera20k_sim-*.exe).FullName
& $sim --include-ignored 'sim::world::planning::tests::' --test-threads=1
~~~

[主测试](../../../../../third_party/vera20k/src/sim/world/planning_tests.rs) 可分项筛选以下符号。

- same_batch_commit_precedes_staged_edit_and_next_batch_commit_starts_path
- two_planned_move_legs_progress_through_spawn_and_master_frame_lifecycle
- appending_from_a_shared_tail_moves_the_whole_group
- ownership_transfer_detaches_path_preserves_generated_event_and_restores_snapshot
- planning_append_rejects_exact_sixteen_and_any_loop
- cell_attack_and_area_guard_tails_are_terminal_for_append
- closed_move_patrol_dispatches_attack_move_through_the_production_receiver

[原版任务测试](../../../../../third_party/vera20k/src/sim/world/planning_mission_tests.rs)另有 7 项。仅在与 [CARRIER](CARRIER.md) 同样的原版资产和 INI 夹具可用时执行下列命令。未启用两项 REQUIRE 且资源缺失时可能提前返回，不计为本次已验证。可重点核查 retail_plan_publication_uses_final_timing_and_yields_to_an_existing_player_move、retail_planned_capture_consumes_engineer_and_clears_its_path 和 planned_special_order_keeps_shared_nodes_after_stop_and_expired_target。

~~~powershell
$env:VERA20K_REQUIRE_RETAIL_INI='1'
$env:VERA20K_REQUIRE_RETAIL_ASSETS='1'
$env:RA2_DIR=(Resolve-Path runtime/ares/rules/carrier-hills).Path
& $sim --include-ignored 'sim::world::planning::mission_tests::' --test-threads=1
~~~
