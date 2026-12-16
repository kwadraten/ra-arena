# Rust 对局模型和 P0 的交叉校验

[校验器](../verification/check_exchange.py) 只读离线产物。它不参与选手进程，也不从游戏引擎读取对局状态。输入限定为同一份没有图层覆盖的原版 INI，拒绝把多层 model 和单层 [P0](MATRIX.md) 混算。须从相同文件生成两边数据。脚本对源码 SHA-256 和模型摘要做一致性检查，不能认证数据来源或证明独立模拟器完全复现引擎。

## 复跑

从 RA Arena 根目录执行。需已安装 Rust 工具链和离线依赖、本地原版规则。输出路径应未占用。已有 p0-v2 时可跳过重新生成并更改 --p0 路径。请勿提交本机输出。

```powershell
python -B -m unittest discover -s sparring/rust/ares/research/verification -p test_exchange.py
python -B sparring/rust/ares/research/rules/rules_model.py matrix --ini ini/rulesmd.ini --out runtime/ares/rules/p0-check
Push-Location sparring/rust/ares
cargo build --locked --offline --profile fast -p ares-bot --bin ares-bot
Pop-Location
runtime/ares/target/fast/ares-bot.exe --rules ini/rulesmd.ini --exchange-audit runtime/ares/rules/exchange-check.jsonl
python -B sparring/rust/ares/research/verification/check_exchange.py --ini ini/rulesmd.ini --p0 runtime/ares/rules/p0-check --audit runtime/ares/rules/exchange-check.jsonl --out runtime/ares/rules/check-report.json
```

## 检查内容

1. 读 mechanisms.json，按首个登记类别、国家 candidate 标记组成非建筑并集。另取[玩家用法索引](../human/PURCHASE.md)指定的 32 个特殊单位、10 个混合单位和 4 个驻防或防御建筑。专项与候选重叠，不能相加。读 matrix.csv 时检查原登记顺序并保留两个对照群体的标签。
2. 按行校验 Rust schema 2、目录、列序、六场景、时域 640 帧与步长 4 帧。目录按标识排序，矩阵每行严格对应第 i 个有序组合，下标由 divmod(i,N) 计算。缺行、乱序、重复和尾行越界都拒绝。未定义条目的类别以注册表为准。无有效装甲或生命值的对象不建已知体型。
3. 实际产生的每个模拟 trial 验证损失在满血内，死亡时刻与归零相符，发射数和未中数有界。资产损失用整数 floor(本方损失 HP × 本方重置价 / 本方满血)，未知或非正价格必须为 null。它是等价损耗，不是钱包变化。缺失试验保持 null。没有子实体时截击场景复用静止场景。
4. 子实体只核单目标中心上限和拦截全损端点。控制只核上限、临时价值与释放归零。寄生、状态、服务、乘员核各自字段与门槛。条件本身不证明接触成功。校验器不会从模拟输出反向补全未观测条件，也不会断言两种模型所有分支应相同。
5. 对每个有序组合以至少一场满足为准统计。with_launch 要求己方发射且敌方产生正资产损失。launch_or_crush 另含己方只有碾压渠道。no_enemy_trigger 再剔除本场敌人自毁触发。前两者也可能混入敌方自毁。三者都不能排除己方在途未中、被击毁后爆炸或因同行动作产生的损失，不能据此归因命中或决定采购。only_unopposed 列出出现了敌方自毁、没有任何主动证据的来源。

## 单层基准

原版规则 SHA-256 为 `3d341ef8a13a4b5ab24af2eef48ac94931ac2bb87d950fe3330a07e2d25672ef`。J 审计 SHA-256 为 `0d27014e8e4778f68c69e83c842ee2c1b64d5a9ca248918cac47387fc6eedad6`。559×559 行，六场景中 1,712,256 个结果通过算术检查，另有 162,630 个空值。唯一 unsupported 方向为 TELE 对 DNOB。以下为有向组合数，括号内为至少一组满足的来源数。

| 口径 | 74×74 | 46×74 |
|---|---:|---:|
| 旧 Primary 比值 | 1653 (42) | 382 (10) |
| P0 双向普通名义比值 | 968 (41) | 268 (12) |
| Rust 至少一场双方价格可计，允许零损 | 4038 (74) | 2246 (46) |
| 同一场双方各有正资产损失 | 1344 (64) | 531 (35) |
| 己方发射且敌受损 | 2345 (48) | 835 (17) |
| 加入仅碾压的情况 | 2448 (54) | 938 (23) |
| 再排除本场敌方自毁 | 2434 (54) | 929 (23) |

74 个来源的普通 P0 单向 2321 组全部对应 direct，控制 180 组、寄生 177 组和子实体 244 组全部对应各自条件标签。专项对应 613、225、177、244。阶段型 70 组取初始槽，不能外推到热机。124 个自毁方向标明 selfDestructs。43 个特殊光标方向按普通伤害处理，接触和可达性仍需外部核实。区别于低估的目标免疫，10 个 CAOS 方向被明确拦截。三工程师拆弹和间谍伪装均为辅助动作。

反例为 close5 的 ADOG 对 DTRUCK。双方第 88 帧归零，模拟损失分别为 200、1500，发射数为 0、1。该结果不支持军犬可以主动换掉自毁车。74 项中没有发射伴随敌损或仅碾压证据的 20 个来源为 ADOG、CAOS、CARRIER、CIVAN、CLEG、DOG、DRON、ENGINEER、IVAN、LCRF、MIND、PTROOP、SENGINEER、SPY、TELE、YADOG、YDOG、YENGINEER、YURI、YURIPR。它们需要各自的条件模型，例如装载投送、控制后维持和掩护、过载及释放、驻扎、拦截窗口、资产所有权变化。不能把这组空缺当作零价值。
