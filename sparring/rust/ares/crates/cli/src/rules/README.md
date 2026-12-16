# 对局规则的条件估计

本目录只读取选手给定的规则层。引擎代码供离线查证，运行时不访问引擎、另一席或研究矩阵。观察中的合法命令优先于任何静态候选。

## 一次目标选择

- `Stats::selected` 先选当前槽，再按空地、海陆做静态筛选。`Stats::hit` 只计这一个槽的常规命中，不在免疫后另挑伤害最高的槽。默认水域按 Naval、Underwater 估计，高空按 Aircraft、BalloonHover、HoverAttack 估计。两栖、桥上、已降落或展开、已被抬起、掩体和同盟交互仍需上下文。没有实际视野时不猜当前状态。
- `Book::get` 的 rider 用于 Gunner，未知乘员不授权槽位。敞篷车按已登车者逐个调用 `Book::rider`。开火距离有 OpenToppedRangeBonus，普通伤害有倍率。此估计未还原最短乘员射程对载具自身的限制。`shelter.manned` 是同类驻军或单车碉堡的近似。
- `Book::stage` 使用外部已知的零基阶段，预热程度未知时用初始槽。`Book::fragments` 的层数从 1 开始，最多两层，只能在实际有合格邻居时计入。
- `Slot::flight` 输入 256 单位一格，输出发射后名义帧数。按 [AudioVisual] Gravity，默认 3、原版 6。Phobos 自动开启时接受单个弹体覆盖，Floater 减半。ROT 非零按 Speed × 256 / 100 截断并封顶 255，假设无需修正方向。ROT 为零按实际水平距离 d，初速 v 取 sqrt(1.2gd) 整数部分。等高抛物线水平速度平方取 (v² ± sqrt(v⁴ − g²d²)) / 2，Lobber 取小根。地形、身高、枪口、目标运动、引信、接触体积、转弯和引擎查表近似均会带来差异。Inviso 的零等待不表示确定命中。特殊轨迹、非瞬时散布及无解情形返回 None。
- `Book::sortie` 把触发器和子实体分开。damage 是一次事件的中心伤害，passes 是满编数量，events_per_pass 是单只上限。delivered 仅在假设 n 只通过、全部事件命中的情况下给出单目标 HP 上限。忽略补充时间、子实体库存或拦截会高估收益。reload 和 refill 分别为 SpawnReloadRate 与 SpawnRegenRate。
- `Stats::channel` 的 updates 是规则更新次数，0 表示无固定持续期或未知。时空消除用单施术者、不中断、同一目标。狂乱需要另有可互伤对象。心控与寄生另走专用接口，免疫位只回答规则免疫。双边并发、断链、争抢、修复和解除另算。

## 资金归因

`Book::service` 预测进场成功后的账面量。按当前血量折算资产只是一种近似。己方修复与敌方接管互斥，中立建筑接管不乘二。未知敌方余额不得换算成预设收入。矿车只计单次装载，工业折扣使用尚未应用此项折扣的车价。对手自毁产生的损失不能证明己方输出。计分时另查命中、确实发生的碾压和任务完成记录。

## 回归

在 Ares 工程根目录执行，默认不需要原版文件。

```powershell
cargo test --offline --locked -p ares-bot --bin ares-bot rules::
$env:ARES_RULES_INI = (Resolve-Path ../../../ini/rulesmd.ini).Path
cargo test --offline --locked -p ares-bot --bin ares-bot rules:: -- --include-ignored --nocapture
```

原版专项检查登记表、代表空层和海层、正常等级的完整有向交叉，验证同一代表状态下普通伤害、寄生、控制、子实体、状态渠道不会重复计价。other 包含能力空白、未满足门槛、后勤和未覆盖分支。不会把这些对象判为没有价值。证据见 [P0](../../../../research/rules/MATRIX.md)、[P1](../../../../research/rules/TECHNIQUES.md) 和 [P2](../../../../research/rules/SERVICES.md)。
