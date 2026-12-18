# 配对消融和离线参数选择

[experiment.py](experiment.py) 是主办方在允许训练的环境中调用 [league.py](league.py) 的 Python 3.11+ 工具。它不链接 Rust 运行时，不读取历史对手文件，不将策略表路径传给对局程序。每局由裁判启动新进程。跨局适应仅发生在独立离线训练器内。正式策略如要采用候选参数，需要审查后显式配置固定常数，禁止比赛时读上局结果、历史对手档案或留出报告。禁止基于己方不可见对手状态在线调整。

## 先预览

在 RA Arena 仓库根目录运行。默认不启动比赛、不写输出。

```powershell
$tool = "sparring/rust/ares/research/verification/experiment.py"
python -B -m unittest discover -s sparring/rust/ares/research/verification -p test_experiment.py
python -B $tool --train-seed 7 8 --holdout-seed 9 --candidate early,push=3 --candidate no_fronts,ablate=fronts
```

上例在一张图、一个己方国家、一个敌方国家、一个对手上需 32 局。训练 2 种子 × 3 方案 × 2 出生点 × 2 地图遮罩 = 24，留出 1 种子 × 2 方案 × 4 条件 = 8。仅测试流程，样本不足以宣布提升。

显式实跑要求已有 main 裁判、兼容的 VERA20K host、Ares 可执行文件、原版游戏和 INI。路径默认见 league.py，接受 --judge、--host、--bot、--game、--rules、--art、--terrain 覆盖。使用已独立核对的 main 完整提交号替换占位符。程序核对裁判目录 commit.txt 和各轮输入摘要，只能证明本轮一致，无法验证某提交号是上游最新提交。全程使用新目录。

```powershell
python -B $tool --run --allow-training --out runs/ares-paired-example --judge-revision <main完整40位提交号> --jobs 1 --frames 60000 --map PCOFDUNE.MAP --side 6 --enemy-side 0 --opponent native-brutal --train-seed 7 8 --holdout-seed 9 --candidate early,push=3 --candidate no_fronts,ablate=fronts
```

若只检查配置传递，可用 160 帧，不能据此比较胜率。主机每 16 帧一次，帧上限在 160–200000 间且能整除 16，默认 60000 帧（对齐上游 VERA AI `--ticks 60000`，即 `3750 × 16`）。每局外部超时保护默认 1200 秒，超时抛出的异常计 error。裁判走到最大帧未决且状态 timeout 才计游戏超时。单轮最多 8192 局、32 个候选、每组 256 个种子，并发 1–8。默认只启一局。真实轨迹须显式 --trace，结果保存在 runs 下，不入库。

## 设计矩阵

* --map 接受 PCOFDUNE.MAP、XMP32S8.MAP、XHAILMARY.MAP、TOUROFEGYPT.MAP。--side、--enemy-side 接受 0–9。各轴可列多个值，按笛卡尔积运行。--opponent 可选 native-easy、native-medium、native-brutal 和 Ares 的各 planner。此工具不读取其他陪练的实现或采样结果。跨陪练黑盒交叉验证由裁判独立承担。
* 同图、己方国家、敌方国家、对手、随机种子、出生点方向、shroud 组成精确配对键。--seat both 保留 Ares 为 p1 并交换两个地图起点。不会轮换 p1/p2 协议顺序，存在玩家顺序效应。shroud 每组分别为开和关。--fog 是另一个独立开关，默认关。--redeploy、--superweapons 对所有组一致。主机、规则、地图摘要、资金、单位、帧限、对手预算必须固定。配置证据见每局 config.json 及各批 inputs.json。
* 训练种子和留出种子必须为正 31 位整数，不得重叠或重复。所有地图、双方、起点与遮罩共享同一划分。只检验新种子的泛化，不代表未知国家、地图和对手。应事前独立选种并隔离留出种子。若看过留出后再修策略，下一轮须另开全新留出组。程序拒绝本次交叉和目录复用，无法证明其他实验从未看过某个种子。
* 默认 base 为 asymmetric、balanced、free=4、nodes=192。每个 --candidate 是一个命名的离散参数点。可重复使用完整候选表达式形成小型网格。命名用小写字母开头，不得重复、冒用 base 或重复同一配置。未显式传入的 Rust 参数按固定的同一二进制默认值处理。显式写出默认值有可能与省略参数产生相同效果，审查时还需比对实际设置。
* 允许 planner=script/sss/pgs/uniform/asymmetric，style=balanced/pressure/economy/control，free=0–8，nodes=0–4096。可调参数名、默认值与边界以 `ares-bot --describe` 的注册表为准，经 --tune 或 --params 传给被测 Ares。对手 Ares 始终使用 balanced、free=4、nodes=192，且无调参与消融。
* ablate 可重复，候选如 `no_pressure,ablate=fronts,ablate=micro`。支持 memory、opponent、scouting、security、fronts、economy、micro、specials、projectiles、routing、superweapons、formation。组合消融只能说明整体差异。欲量化某一项，其他参数必须相同。不应把未触发技能的对局算成技能效果为零的实证。

## 优化和统计

以事前给定离散网格做非神经穷举。训练结果全部有效才选择，先最大化胜局，再最小化负局，再最小化超时，仍相同取先列出的方案。仅在非消融候选中选挑战者。若都为消融，只验证训练集最优消融且保留基线策略。挑战者须严格优于基线并且无消融才能写入锁定策略。锁定策略是供审查的单行全局参数表，没有自动部署或按对手记忆。挑战者训练不优于基线时，留出仍比较该挑战者和基线。留出结束不能改表。决策阈值如需推广应由新的独立试验确认。

各阶段报告综合、按图、双方国家、对手、起点和遮罩的单轴结果。每个方案给出胜、负、平、游戏超时、error、invalid、unverified。胜率分母仅含前四种，游戏超时视作未胜。无效、缺少原生 AI 证明、进程故障都不能算胜负。配对对比丢弃任一方无效的整对，并单列剔除数。有任何无效则停止选参或标记留出不完整。缺行、重复、越界、变更裁判、配置不匹配直接报错。不要补零或挑选成功子集。

* descriptive_wilson95 为单局胜率的描述性 Wilson 区间。同一随机种子的不同地图和座位并非独立重复，不能用区间是否交叠判断配对差异。
* 每个配对计算挑战者是否胜减基线是否胜，取值 −1、0、1。按种子先等权汇总各场景，再对同规模种子组均值等权平均，等价于完整矩阵下的配对均值。gained 与 lost 只统计胜利指示量变化。以独立种子组为假定，取 Hoeffding 双侧 95% 半宽 `sqrt(2 ln(40) / 种子数)` 并截到 [−1,1]。若种子挑选有偏、相关或很少，该区间不能支撑强结论。缺对时不显示该区间。训练期和分组切片是探索性结果，没有做多重比较修正。只预先指定留出整体对比作为主要验证。
* diags 的 opportunities 是机会计数。skill_*_claim、*_attempt、*_selected、*_order 是触发代理。submitted 仅为当前战斗模块提交动作数。verified 与 observed_state_change 标记局内观测变化，不保证与某次动作有唯一因果关系。ranked_arrival_after_spy 等弱代理保留为未归类。reported_games 是 league 报告了该字段的局数，缺失不等于从未有过机会。各事件的 total 可能含多步重复，不能相除当成功率。技能获益需另核对相同对象、时窗、成本及反事实，并比较配对胜负。

## 审计与恢复

plan.json 记录完整网格和划分，分批调用清单对应各组，train.json 记录训练结果。locked.json 在留出前写入训练报告摘要、输入摘要、挑战者和参数表。holdout.json 关联其哈希。摘要包含 league 记录的二进制、规则、地图 atlas 和脚本内容，不能证明所有底层游戏素材完全一致。错误发生后保留原目录。修正原因后用新目录和未污染的留出种子重新执行，避免部分结果拼接。工具没有自动重试或跨批增量训练。

[test_experiment.py](test_experiment.py) 覆盖合成数据和真实 league.cli/play 的替身裁判路径，含参数污染、遮罩与出生点错误、训练泄漏、超时、缺失配对、统计边界、策略锁定、错误与恢复。测试不依赖商业素材，不调用真实裁判。
