# 受矿格阻挡时的建筑延伸与基地收展

**结论**　原版灰熊、犀牛、狂风、天启等可以清掉普通矿和宝石。灰熊命中动画中帧会减少矿量，即便 AP 没有开启 Tiberium，矿物覆盖层也没开 ChainReaction。空步兵车、幻影、光棱车和普通武装采矿车不能照搬这个办法。持续强攻会打坏落在同格的己方新建筑。必须主动中断，并给在途攻击留时间。

## 三套规则独立核对

以下源码路径相对 third_party/vera20k/src。离线工具 clearance.py 同时读 rulesmd.ini 与 artmd.ini。输出逐车、逐静态槽位的条件结果，含空海单位和不可常规购买的注册项。不会从“存在一个槽”推断必能对地发射。未解析的分支以 null 表示，不能据此下令。

1. sim/world/mod.rs 的 SimulationAreaDamageCellPrelude、sim/combat/combat_aoe.rs 及 sim/combat/world_receiver.rs 中的区域伤害受场景无伤、是否影响资源、弹头 Tiberium、实际覆盖层 Tiberium 和 ChainReaction 共同限制。正伤害按整数除以 10，商大于零才进入减矿。原版覆盖层注册表内 72 项矿物，40 项明确 no，32 项未写、默认关闭。空 FV 普通 HoverMissile 伤害 25，HE 允许，但在原版没有这条通道。修改当前矿层 ChainReaction 后每次符合条件的直接事件可扣 2，满格需 6 次。不要用溅射猜测未授权格的收益。
2. sim/combat/detonation_anim.rs 的 damage_band 对普通陆地正伤害取零基下标 min(伤害整除25, 动画数−1)。特殊水花、随机列表、扩展规则、实际伤害修正与不同模式需重选。sim/anim_class/ai.rs 的 Middle 要求储存的高度减地面高度小于 30。sim/combat/smudge_dispatch.rs 的 anim_middle_marks 在 Crater 分支先对动画落格发出 6 的减量，再尝试放痕迹，画面没留下弹坑也可能已减矿。同时有 Scorch 和 Crater 时走随机分支，不能保证每次扣矿。无飞抵、被拦截、弹着漂移、动画被抑制或过高也不可记入。建筑死亡产生的别类痕迹不能套用。
3. sim/anim_class/ai.rs 的 Start 另有 TiberiumChainReaction，可对动画所在矿格直接请求当前密度加一。原版 artmd.ini 中仅 TWLT070T 开启，未发现原版弹头 AnimList 直接选择它。不能把相似名称 TWLT070、地貌主题或 Temporal 算成此效果。引擎的时空消除地面请求另受 host 策略拒绝。CLEG 在本夹具中确实存在，但 60 个观察步均未提供目标格强攻。

### 矿量与收益

sim/tiberium/mod.rs 的 reduce_tiberium 令 d 为现有 OverlayData，r 为本次非负请求。若 r ≤ d，仍有覆盖层，剩余 d−r，返回量为 r。若 r > d，清除覆盖层并同步重算地表，返回量仅 d。因而

- 清格工作量是 d+1，确定每次扣 q>0 时至少需要 floor(d/q)+1 个**实际减矿事件**。d 为 0 至 5 时需要一次弹坑，6 至 11 时两次。公开地形没有密度，不能用地图初值断言当前还差几次。
- sim/miner/miner_system.rs 中普通车每次最多取 1。空余容量 s，忽略生长、争抢和卸车，最多可装 min(d,s)，仅 s>d 才能一趟清格。恰好 s=d 会留下密度零的障碍。若 atlas 初值按 d+1 记录，则静态可运斗数需逐格扣一。满格可毁掉的未加成潜在普通矿或宝石分别为 11×25=275、11×50=550，现金要卸货后才能确认。重复生长或邻格蔓延会改变此界。
- 只按预计己方可采份额和折现后的卸货净值计损失。建议比较清路后提前交付价值、免绕路收益，与矿损、车辆离岗、友伤风险。开工前锁定确切链路和少数阻塞格。能采就优先估算定点采矿并让出占地。先选不压矿的等效落点，不能因地格已探明向未授权位置补打。

## 合法动作及取消

engines/vera/host/src/actions.rs 的 near、cell_kinds 和 nearby_cells，policy.rs 的 allows_force_ground 及 view.rs 的 unit_actions 共同决定候选。当前可见、非自身地格、切比雪夫距离最多 5、角色为战斗、游戏判定为可强攻且非 temporal。候选还受方向、半径采样和预算限制。探针只用当步地形 kind=5 与当步本车同一地格 force_attack 或 harvest 候选的交集，原样回复候选 id。基地部署、移车、生产和放置同样只取现有候选。唯一参数化操作是对当步己车具备的 stop 或 guard 能力按当前 tick 和本车 id 发请求。无地形更新、未见候选、已提交命令都不证明清格。真实策略在丢失确认、任务被替换或超时也应主动取消并跟踪回执。

清除后必须检查整块地基。sim/build_site.rs 的 overlay_admits 一般拒绝含矿格，LaserFence 是特殊例外，本版未找到开启的原版建筑。下面的地貌不一定准建，仍有坡度、占用、建筑间距、视野与产线条件。探针在此单格看到沙地 kind=7，再核实 GAPOWR 的准确候选和后续己方建筑。放置候选非穷举，不能把缺候选一律记作地表失败。

## 公开裁判干预

基线 02864e88294c3370fb0de7aeb602d8118ed30168，使用本机配套 judge-fire 快照，host 报 VR1 v6、vera 0.4.9、patch arena-2。RaArena.exe SHA256 为 21E790026582C033FD5899DA0490F40FF84F37C794BF430F9282212A1BB6004D，ra-arena-vera.exe 为 BE28BB0C1962CE100A0B99ADBC7EE2FC3D0CAD31A4EF1506390B00C293218CB1。不要把本快照等同其他版本。

在本机 PCOFDUNE.MAP 副本中于 (59,81) 新增孤立 TIB01 或 GEM01，默认密度 11，试验车从东 3 格起步。本席盟军起点 0，另一席等待，种子 42，有黑幕，16 帧一步。下表每种试验单独开局。车辆是场景生成，不能据此断言能生产该车。除指定规则改变外均用原版单位数值。81 场探针包含调试、重复和边界运行，均正常达到帧限、无席位故障。它们不是独立随机样本，也不评估胜率。诊断中的 cleared 是该夹具首次出现 kind=7 的帧，place 是首次有精确放置候选，sent 为实际发出放置请求，built 为首次看见己方电厂。不能从此推断准确落弹帧。

|处理|首次指令|清格|可放|已见电厂|
|---|---:|---:|---:|---:|
|等待、原版 FV，普通矿和宝石|无或384|至944未清|无|无|
|MTNK，普通矿或宝石|384|480|528|544|
|HTNK、TNKD，普通矿|384|496|528|544|
|APOC，普通矿|384|432|528|544|
|LTNK、ROBO，普通矿|384|480|528|544|
|HOWI，场景车|384|528|528|544|
|SREF、MGTK、YTNK、普通 HARV 强攻|384|至944未清|无|无|
|FV，矿层开启 ChainReaction，普通矿或宝石|384|544|544|560|
|MTNK，将 AP 动画改成 XGRYSML2|384|至944未清|无|无|
|MTNK，提前或等候电厂就绪|128 或 528|224 或 624|528 或 624|544 或 640|
|CMIN，无矿厂定点采矿|384|至944未清|无|无|
|CMIN、HARV，各有对应矿厂，普通矿或宝石|384|752|1008|1024|

有矿厂组用中立矿厂转交干预，观察到货量 11。矿厂带来低电，电厂就绪帧从 528 推迟到 1008，不能把 480 帧差额归因于采矿本身。密度 0 的 CMIN 组 544 清完但货量仍为 0。提前清矿可在 528 就绪时直接放置，较等就绪才开火提前 96 帧。128 开火相对 384 并未再提前交付，还增加了维持任务时间。

**取消与在途反例**　3 格灰熊 384 只下令一次和重复下令都在 480 看到清空。416 就移走会让满格未清。放任强攻的单次指令组 544 满血，592 降到 95%，1392 只有 20%。480 主动移车组至 1392 仍 100%。停止输入不等于停止射击。

在普通矿 32 组停止试验中，首令统一 528。3 格灰熊 stop / guard 在清格后延迟 0、16、32、48、64 帧同帧取消并放置，以及 3 格犀牛、狂风、天启延迟 0、48 帧 stop 均保持满血。另 16 组取 5 格灰熊和天启，密度 0、11，延迟 0、16、32、48 帧。仅灰熊延迟 32 帧两组在放置后首个观察步即 95%。两个反例分别将 stop 后等待改为 16、32、48 帧，6 组都保持 100%。因此本条件下最短已测稳妥等待是一轮。其他距离、规则、弹道、交叉火力或命令失败均不能套用。建议等所有获权车辆确实停止，再按最慢在途时间向上取整到观测轮次并至少等一轮。等候时继续检查是否重新长矿及是否仍需原落点。

## 盟苏分基地

AMCV 前置 GAWEAP 与 GADEPT，SMCV 前置 NAWEAP 与 NADEPT，原价均 3000；生产受实际候选控制。GACNST、NACNST 有对应 UndeploysInto，均为 4×4 地基。sim/world/world_spawn.rs 的 can_undeploy_building_runtime 与 construction_yard_redeploy_core_gate 要求结构、非搭建或拆除动画、转换目标存在、人类授权或相应委托策略、房间启用 mcv_redeploy、未被心控。这里不检查是否唯一基地或出厂国籍。host 还需开启 undeploy 扩展。收起用 undeploy，出售不会替代它。

异地 deploy 受 actions.rs 的 deploy 和 can_deploy_slash_unload 检查。当前或排队 Unload 时不重复下达。大地基从车格各减一作为原点，检查时抬起本车，不要求普通建筑链相邻。仍需满足全地基条件、转向与转换完成。逐步确认原建筑、己方新车、异地新建筑和生产候选，保留主基地作为退路。相关证据为源码与引擎原生测试，不含双基地全流程实局。

## 复现

仓库根目录 PowerShell，使用本地用户数据。每组指定新的输出目录，不能覆盖已有证据。脚本不修改引擎或游戏。最后两例复现五格距离、满矿、迟停时同帧放置与等待一轮对比。

~~~powershell
$r = "sparring/rust/ares/research/rules"
python -B "$r/clearance.py" --out runtime/ares/rules/clearance-check.json
python -B -m unittest discover -s $r -p test_clearance.py
python -B "$r/clearance_probe.py" --out runs/ares-clearance-check
python -B "$r/clearance_probe.py" --out runs/ares-clearance-check-gem --gems
python -B "$r/clearance_probe.py" --out runs/ares-clearance-check-types --case rhino apoc lasher prism mirage gekko robot destroyer howitzer miner-fire chrono
python -B "$r/clearance_probe.py" --out runs/ares-clearance-check-time --frames 1408 --case early once late cancel depart no-crater cmine miner
python -B "$r/clearance_probe.py" --out runs/ares-clearance-check-zero --frames 1216 --density 0 --case cmine mtank cancel
python -B "$r/clearance_probe.py" --out runs/ares-clearance-check-stop --case stop guard halt-rhino halt-lasher halt-apoc
python -B "$r/clearance_probe.py" --out runs/ares-clearance-check-hit --distance 5 --lag 32 --wait 0 --case stop
python -B "$r/clearance_probe.py" --out runs/ares-clearance-check-safe --distance 5 --lag 32 --wait 16 --case stop
~~~

clearance.py 对 tools/spatial_oracle/harvest_field.json 的 reduce 部分逐行对照余量与实际返回量，16/16 一致。独立 VERA20K sim 审查使用原版数据要求开关，clearance-a.log 16/16 与 clearance-b.log 21/21。前者覆盖覆盖层门、原版强攻、矿格衰减、收车和展开，后者含 sim::combat::smudge_dispatch 与 sim::combat::detonation_anim。原生预言机、合成引擎测试和公开裁判的本席观测是三个不同级别的证据。
