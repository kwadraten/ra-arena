# Ares 证据与复验入口

以下命令从 RA Arena 根目录执行。运行时数据、比赛输出和二进制不提交。所有示例均限主办方自己的可信程序。使用 Python 3.11+。新一轮选择新输出目录。

- [区分对手、引擎版本与行动频率](COMMANDERS.md)
- [冻结参数、换边与独立留出](OFFLINE.md)

## 观测回放

`league.py --tap` 让 Ares 席位在每局目录留下 `ares.tap.in.gz` / `ares.tap.out.gz`（原始 stdin 与 stdout 字节，gzip 后落盘）。Ares 是 (参数, 静态输入, stdin 字节) 的确定函数，[replay.py](replay.py) 不开引擎即可复跑：

```powershell
python -B sparring/rust/ares/research/verification/replay.py check runs/<run>/0000
python -B sparring/rust/ares/research/verification/replay.py diverge runs/<run>/0000 `
  --ablate-each --jobs 4 --out runs/<run>-diverge-0000.json
python -B sparring/rust/ares/research/verification/replay.py summarize runs/<run>-diverge-*.json `
  --out runs/<run>-diverge.json
```

`check` 用对局 config.json 记录的参数（剔除 `--diagnostics`/`--metrics`/`--tap` 三个 create_new 输出）重放，stdout 必须与 `.out` 逐字节一致，否则报首个不符行号与帧。`diverge` 对每个变体（`--variant 名=标志` 或 `--ablate-each` 取二进制注册表全部模块）比较应答流，记录首个分歧应答序号、tick 与对应输入帧；默认在首个分歧处终止，`--full` 继续统计全部不符步数（首个分歧后输入由基准行为产生，属离策略对照）。`summarize` 跨局汇总每变体的分歧率与首次分歧帧。`--bot` 可换别的构建回答“新二进制对旧观测是否改决策”；缺省用运行目录冻结的 ares-bot.exe，静态输入文件存在且与 inputs.json 哈希一致才允许复跑。输出一律在 `runs/` 下新建文件，不覆盖。

## 消融（核心开发方法）与辅助离线管线

**消融（Ablation）是 Ares 的核心开发与准入方法**；离线学习管线（`spsa.py`、`value.py`、`calibrate.py`、`offpolicy.py` 等）仅保留为辅助分析工具，**不作为主要开发方法**：

1. **新打法消融准入**：调研人类与其它 Bot 打法后，尝试融入**贝叶斯战略—兰彻斯特战役—非对称搜索战术**体系；加入后必须与旧版基线实跑对战，**不能胜过旧版即消融不通过，不予合入**。
2. **赛季前全量 Bot 消融**：新赛季前若 Ares 有更新，必须与仓库 `bots/` 内评测出的**所有 Bot** 进行对战消融（平局/超时不计为胜）。

`league.py`、`experiment.py`、`ablation.py` 与 `spsa.py` 默认单局上限均对齐上游 VERA AI `--ticks 60000`（60000 帧、`--timeout 1200` 秒），且默认开启 `--redeploy`（`mcvRedeploy: true`）。`league.py` 另提供三项离线研究参数（不能与 `--planner baseline` 同用）：`--learn-log` 输出逐帧结构化日志 `ares.learn.jsonl.gz`；`--director-tau`（0–100000，默认 0）与 `--director-seed`（>=0，默认 0）控制 Director softmax 探索采样，仅用于离线采样探索，正式评测与 `offline.py` 复核禁止开启。

- [ablation.py](ablation.py)：先 `design --out runs/<d>.json`（可用 `--diverge-summary` 跳过零触发模块、`--deps` 传播依赖）生成随机分组消融设计，再 `run --design runs/<d>.json --out runs/<out> --allow-training`（默认 60000 帧 / 1200 秒）运行配对并做岭回归（`--ridge`）与配对自助法（`--bootstrap`）；`analyze` 对 `--results` 或 `--results-dir` 离线重算。
- [spsa.py](spsa.py)：`run --layer micro|macro|full --out runs/<out> --allow-training` 在归一化空间（`scale=log` 且 `min>0` 用对数尺度）执行配对 SPSA。参数集必须用 `--layer` 或 `--params-prefix`/`--param` 显式给出（未传 `--frames` 时三层分别默认 6000 / 30000 / 60000 帧）。`--initial-params` 指定起点，`--pairs-per-iter` 设每轮每臂对局数，`--timeout-score asset`（默认）给超时局打经快照核验的资产差密集分（`zero` 记 0），`--tap` 记录正臂输入。梯度只分给两臂被证明下了不同指令的参数：`--tap` 时用同一批录制输入重放负臂，整对应答相同则该轮梯度为零；`--activity` 传入 `activity` 的测量结果，剔除在录制上从不改变指令的参数；两者都没有时退回整数不等。每轮结束原子写入 `history.jsonl` 与 `state.json`，`--resume-state` 从中断处续跑。最终 `best-params.json` 只来自固定面板：起点、终点和 `--select-candidates` 个冻结试探臂在 `--select-panels` 局相同场景上与注册表基线配对比较（`selection.json` 记录各候选差值）；跨轮裸分只作诊断，不参与选优。注入评估函数时不跑对局，此时 `best-params.json` 是得分最高的试探臂，`selection.json` 标记 `held_out: false`。`activity --tap-game <dir> --layer ... --out runs/<a>.json` 对每个参数单独加减 `--delta`（归一化空间），在录制输入上重放并统计改变了指令的局数。`halving-plan` 计算连续减半预算表。
- [dataset.py](dataset.py)：`build <run_dirs...> --out runs/<ds>` 关联 `summary.json`、`ares.learn.jsonl(.gz)` 与 `positions.jsonl(.gz)`，生成 `value.jsonl`、`belief.jsonl`、`lanchester.jsonl`、`director.jsonl` 与 `manifest.json`。`belief.jsonl` 的 `true_hidden_army` 与 `belief_audit.py` 的 `hidden_now` 同口径：对手全价非建筑单位总值（裁判快照 `stats.unitValue`）减当前学习步同帧 `ares.tap.in(.gz)` 中可见的全价非建筑敌军单位（跳过建筑、防御与 `Neutral`，未知类型记 0），不受血量加权影响。`--rules` 指定规则 INI，未传时使用仓库 `ini/rulesmd.ini`（若存在）；缺少规则表或该帧观测流时标签为 `null`，不回退到旧的健康加权视野值。合成夹具测试见 `python -B -m unittest test_dataset`。
- [value.py](value.py)：`train <value.jsonl> --out runs/<val>.json` 拟合状态价值模型 $V(s)\in(0,1)$（默认仅用可观测量，`--include-snap` 纳入快照）；`eval` 评估已有模型；`validate-truncation` 校验截断局与完整局的 Spearman/Kendall 秩相关。
- [calibrate.py](calibrate.py)：`belief <belief.jsonl>` 与 `lanchester <lanchester.jsonl>` 计算原始预测及 Platt / Isotonic 校准指标（Brier、ECE、RMSE）。按 `game_id` 把整局分到训练和验证两侧（`--val-frac`，默认 0.25），在训练局上拟合并同时报告 `train` 与 `val` 指标；只有 `val` 能说明校准是否泛化。不足两局或缺少 `game_id` 时退回样本内并标记 `held_out: false`。分层结果仍是样本内，同样带该标记。`income900` 的标签是 `true_income900`，即同一时间窗内实际到账的现金（`credits` 差值加 `spent` 差值），不是支出增量：对手只存钱不花时，支出为零，用支出当标签会把完全正确的收入预测判成错误。缺少 `true_income900` 的旧数据该指标直接置空，不回退到 `true_spend900`；每项结果都带 `target` 字段标明所用标签。
- [offpolicy.py](offpolicy.py)：`eval <director.jsonl> --params ...` 以 IPS / SNIPS / DR 与 ESS 评估 Director 权重；`optimize <director.jsonl>` 在 `--min-ess-frac` 约束下离线搜索权重，候选仍须经 [experiment.py](experiment.py) 配对复核。置信区间默认按局整组重采样（`--bootstrap-by game`），因为同一局内的行高度相关；逐行重采样会把区间收窄。
- [belief_audit.py](belief_audit.py)：`audit <run 或对局目录...>` 用规则表全价（非建筑单位、按类型 Cost，未知类型记 0）、裁判快照 `positions.jsonl` 与 Ares 观测流 `ares.tap.in.gz` 重算敌情模型标签，再与 `ares.learn.jsonl(.gz)` 的预测逐项比较：`hidden_now`（对手全价非建筑单位总值减当前可见敌方单位总值）、`hidden_never`（截至该帧从未见过的兵种价值）、`capacity900`（此后 900 帧 `producedByType` 差量按全价计）、`income900`（同窗 `credits` 差加 `spent` 差，负值记 0）、`cash` 与主导经济档位轨迹。步对齐沿用 `dataset.py`：取帧号不早于学习步且相差不超过 `--tolerance` 的首个快照；900 帧窗口要求恰在快照后 900 帧还有快照。`pricing` 先逐快照核对规则计价与裁判 `stats.unitValue` 是否一致，不一致或含未知类型时列出。合成夹具测试见 `python -B -m unittest test_belief_audit`。

## 行为响应的配对复验

先冻结双方程序、裁判、规则、地图、阵营、出生点、帧数和种子。每个场景从头启动两局，只改变 Ares 的响应开关。同时保留同版自博弈、对冻结版本的比赛和参赛者对照。以对手程序的哈希区分同名提交。Ares 的对手可以是另一个使用相同二进制的 Ares，只在被测席位关掉响应。换边时双方一起交换出生点。开局筛查与完整对局分别报告。

以下为仓库根目录下的最小例子。沿用 `league.py` 的本地安装位置和原版资源要求。两个输出目录与复验目录都必须是新的，输入文件要保留在原位。

```powershell
$v = "sparring/rust/ares/research/verification"
$game = @("--map", "PCOFDUNE.MAP", "--mode", "yr:battle", "--planner", "asymmetric",
  "--opponent", "native-brutal", "asymmetric", "--seed", "61", "73", "--seat", "both",
  "--side", "6", "--enemy-side", "6", "--tap", "--diagnostics", "--frames", "60000")
python -B "$v/league.py" @game --ablate early-response --out runs/response-off
python -B "$v/league.py" @game --out runs/response-on
python -B "$v/response_trials.py" --league-base runs/response-off --league-new runs/response-on --holdout-seeds 73 --out runs/response-audit
python -B "$v/path_search.py" runs/response-audit/pairs.jsonl --arms runs/response-audit/arms.json --budget 8
```

对比中局时，在以上两次启动中都加 `--response-from 3200`。被测席位从开局积累观察，直至首个帧号不小于 3200 的决策才允许启用快速响应。对照席位仍按 `--ablate early-response` 全程关闭该模块。复验会拒绝早于指定帧的指令分歧和响应记录。该方法按原种子从头模拟，两局均须付出前缀的计算成本。

全名单用已按项目流程验证的 `league.py --entrants ... --opponent entrants`，两次使用同一批提交与国家。比较两个不同版本时必须固定对手。让对手跟着测试版本一起更换会被拒绝。标准地图的联赛目录会按任务匹配，验证原始输入哈希、对手凭据、席位、裁判结果与回放。适配范围及单独运行目录的输入格式见 [response_trials.py](response_trials.py)。单独运行目录依赖主办方记录的构建哈希，无法独立追溯所有资源。

1. 先查 `audit.json` 的缺臂、过期输入、无效结果与前缀不一致等排除理由。工具不会执行输入记录指定的程序。
2. `pairs.jsonl` 记录首次不同指令所在帧、之前的观测及回复摘要、两边指令和终局。仅当同一帧之前的裁判状态哈希一致，且 Ares 收到的观测也一致，才可作为配对。无差异时还要核对终局。该方法未复原双方内部记忆，也未执行独立引擎重放。配对收益只适用于整套策略变化。
3. `search.json` 按首次指令差异时及此前 128 帧内最近的非空响应和测试方案分组。响应名是分类标签，未必就是指令改变的原因。相同指令只计覆盖。胜、平、负取 1、0、−1，收益为新减旧。任一局达到帧数上限则单列为 `censored`，不计收益；仅双方均胜时统计节省帧数。
4. 训练样本按轮次衰减，默认每轮权重乘 0.85。优先级基于平均收益、最差对手收益与低样本探索奖励。优先复核退步，再在对手间轮换。短局上限触发 `extend` 时，以相同种子延长双方比赛。种子为空时另取训练种子。留出局只做独立汇总，不入队也不改变衰减时钟。
5. 新轮次保留独立目录，用 `--round` 标记。仅合并实验条件可比、场景不重复的配对记录。长局复测应替代对应短局，不能把同一种子反复计为新样本。通过消融之前，不把搜索分数写入运行时。

在本目录执行 `python -B -m unittest test_path_search test_response_trials` 可复验合成的正常、失败、换序、反例和留出情景。

## 证据分层

| 层 | 能回答的问题 | 不能推断 |
|---|---|---|
| 玩家资料 | 该测什么，有哪些反例 | 当前版本一定可行 |
| 配置与源码 | 原始值、默认值、引用链、代码路径 | 对局中一定触发 |
| 条件模型 | 给定假设可推导哪些结果 | 假设在实局一定成立 |
| 原生对照 | 离线公式能否重现特定参考输入输出 | 其他状态或地图也正确 |
| 模拟层测试 | 当前构建能否完成被断言的状态变化 | 陪练可下令、操作有收益 |
| 裁判配对 | 同条件下改变一项决策的实际差异 | 跨国家、地图、版本和对手的普遍胜率 |

每条记录至少保留 ID、规则和地图版本、预测量、控制变量、正反例、判据、未建模条件。匹配数是检查项数，同一轨迹内的记录不独立。重复使用同一原生样本不能当作新增证据。原版文件哈希与实际对局的合并规则哈希分开记录。

## 从知识到可检验命题

- [规则目录](../rules/README.md) 追踪全部登记和静态交换。按相同 SHA-256 关联[生产、经济、资产](../rules/ECONOMY.md)、[速度、部署、移动攻击](../rules/MOBILITY.md)和[碾压、控制链接、过载时钟](../rules/INTERACTIONS.md)。字段缺失要核对引擎默认值。缺少整节仍保留未知。
- [玩家调查](../human/README.md)与[九项复核](../human/VALIDATION.md)保留原始出处、对照和适用版本。H01 的未满载回矿必须额外验证是否能通过接口主动实现。H02 的动态多线需要相同资源的整局对照。H03 驻员存活和通用地堡避免损失分别验收。H04 停电开始与恢复分开。H05 不能由观察间隔推出实际冷却。H06–09 要区分现金、资产、临时使用权和机会成本。
- 对反例先构造最小失败输入，标明推翻的是公式、动作资格、触发时机还是收益外推。修订模型后保留旧预测对照，再使用未参与修订的地图或种子复测。

## 开工时机对照

[实验脚本](cash_probe.py)以 Python 独立实现受控 v2 测量席，只向裁判提交本步候选。双方均展开、建本国电厂和矿场，选择第一合法位置，之后等待。两局保持另一席的策略不变，只改变第 0 出生点的矿场申请延迟。检查帧序列完整、开局相同、地图及规则哈希一致、实际申请帧差、矿场落点、总支付与故障。没有收入或样本不全时拒绝生成结论。只比较同侧跨局数据。

```powershell
$base = "runs/ares-pair-$(Get-Date -Format yyyyMMdd-HHmmss)"
foreach ($side in 0,5) {
  foreach ($seed in 42,73) {
    python -B sparring/rust/ares/research/verification/cash_probe.py --out "$base/train" --side $side --seed $seed
  }
  python -B sparring/rust/ares/research/verification/cash_probe.py --out "$base/check" --side $side --seed 119 --map XHAILMARY.MAP --delay 224 --frames 6400
}
python -B sparring/rust/ares/research/rules/check_curve.py ini/rulesmd.ini "$base/train"
python -B sparring/rust/ares/research/rules/check_curve.py ini/rulesmd.ini "$base/check"
```

默认从 dotnet/Arena/bin/Release/net8.0/RaArena.exe、target/release/ra-arena-vera.exe 和 runtime/yr 读取，使用 --arena、--host、--game 覆盖。正常到帧上限也可能返回 2，按实际结果确认。用 prebuilt 主机实测，不将其与重新编译的模拟层测试二进制混同。

### 可回归的观测边界

[曲线验证器](../rules/check_curve.py)读取开工帧和当时余额，以原价和固定单产线周期预测每次扣款，不从后续余额拟合金额。观测时刻 d 只累计相对开工时刻严格小于 d 的付款。相等时仍看到旧余额。每 16 帧观察，若周期为 p，则首次放置预测为开工后 16 × (floor(54p/16) + 1) 帧。仅适用于本实验资金充足、持续生产、落点可用的条件。

沙丘一角的八局共 848 个电厂和矿场生产样本。把同帧扣款计入会错 60 项，严格小于时全匹配。万福玛利亚四局留出测试 424 个样本，对应 30 项和 0 项错误。合计 24 次首次放置时刻均匹配。仅验证观测投影，不代表已识别引擎内部所有执行先后。

| 地图 / 国家 | 申请延迟 | 首次回款观测帧，早 / 晚 | 早开最大现金领先 | 截止余额，早 / 晚 |
|---|---:|---:|---:|---:|
| 沙丘一角 / 美国 | 480 | 2752 / 3232 | 500 | 8700 / 8200 |
| 沙丘一角 / 利比亚 | 480 | 3616 / 4096 | 1000 | 8400 / 8400 |
| 万福玛利亚 / 美国 | 224 | 2864 / 3120 | 1000 | 11200 / 11200 |
| 万福玛利亚 / 利比亚 | 224 | 3728 / 3968 | 2000 | 11400 / 11400 |

沙丘两种子在上述指标一致，最后观测 5392 帧。万福最后观测 6384 帧。沙丘地图和规则哈希为 65ca54122cbc7d8f、328c2c84b6541838，万福为 124a7b8a73e1911b、d251c62375470a03。反例推翻“早开多少帧就早回多少帧”和“期末同余额等于中途无收益”。该实验没有测提前卸矿、再投资或胜率。观测帧有 16 帧采样粒度。

## 直接复核当前模拟层

此项显式运行，不属于 Ares 的 Cargo 图。需要本机原版素材、引擎测试依赖缓存和可用的 Windows Rust 环境。引擎的零售夹具要求第三方检出树下 ini/ 中存在匹配的本机原版 rulesmd.ini 和 artmd.ini，部分还使用原版 Hills.mmx。缺少时不要替换成其他地图或取消检查。

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PWD "runtime/ares/engine-check"
$env:CARGO_PROFILE_TEST_DEBUG = "0"
cargo test --manifest-path third_party/vera20k/Cargo.toml --locked --offline -j 5 -p vera20k-sim --lib --no-run
# 使用上条命令实际打印的测试二进制路径。如果有多个构建，显式指定刚刚生成的那个。
$sim = (Get-Item runtime/ares/engine-check/debug/deps/vera20k_sim-*.exe).FullName
python -B sparring/rust/ares/research/verification/engine_check.py $sim --game runtime/yr --out "runtime/ares/check-$(Get-Date -Format yyyyMMdd-HHmmss)"
```

在单独终端执行以免影响后续构建目录。脚本逐个启动指定测试，强制开启零售资源检查并记录二进制哈希。缺选择器、缺夹具、超时、未运行、断言失败均返回非零。inspect_fixture 是待人工核读的错误，不属于通过。

当前基准为 c1eb7877ccc218c4c60fd7ebd07f349d3fecbac8 的模拟层。38 项中首次 31 项通过，5 项用与资源包哈希相符的本机 INI 复验后通过。另有两项无法确认。

- retail_rules_name_the_spy_and_what_it_enters 需要 Hills.mmx，当前资源未提供。
- [停电恢复测试](../../../../../third_party/vera20k/src/sim/scenario_tests/spy_infiltration_retail_tests.rs#L199)在恢复前要求旧生产步进计时器仍有剩余，但实测未满足。当前源码和旧测试程序均复现，尚未判定是测试场景时相变化还是模拟问题。不能从这里推广出断电一定重置或暂停生产。
