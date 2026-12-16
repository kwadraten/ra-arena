# 速度、部署、移动攻击 · 原版字段和时间窗口

从 RA Arena 根目录运行。工具用原版全体登记对象生成条件特征，附带少量有明确假设的算例。原生样本和模型算例分开输出，输入路径为可信本机资源。每文件限制 8 MiB。

```powershell
python -B -m unittest discover -s sparring/rust/ares/research/rules -v
New-Item -ItemType Directory -Force runtime/ares/rules | Out-Null
python -B sparring/rust/ares/research/rules/mobility.py ini/rulesmd.ini third_party/vera20k/tools | Set-Content -Encoding utf8 runtime/ares/rules/mobility.json
```

本机原版提取 559 个 ID，其中 553 个有定义，154 个基础速度大于零，14 个显式 OpportunityFire。缺定义保留 null。输出同时保存原文速度、速度类型、移动区域、部署和各载具槽位的条件门。地图与当前状态未参与，禁止当作实际动作白名单。

## 速度

[规则读取](../../../../../third_party/vera20k/src/rules/ini_value.rs#L1577)使用整数。缺失或 −1 沿用前值，初值 0，空串重置到 0。[基础换算](../../../../../third_party/vera20k/src/util/fixed_math.rs#L58)为 v = min(255, floor(256 × clamp(Speed,0,100) / 100))。一格为 256 内部距离单位。理想匀速步进取 floor(v × clamp(f,0,1))，f 为当前速度比例，距离非零且步进为零时到达时间未知。给定长度 L，到达帧估计为 ceil(L / 步进)。

原版 MTNK 的 Speed 为 7，v 为 17，HTNK 为 6 和 15，DRON 为 10 和 25。假设匀速沿 10 格直线行进，得到 151、171、103 帧。半速 MTNK 步进为 8，需 320 帧。比例取整后，半速不一定只多花一倍帧。未计转向、加速、路径、地形、运输、状态修正和特殊移动器。这里以帧记账，不混用引擎内部标称秒和 RA Arena 展示的游戏秒。

## 部署

[载具部署分支](../../../../../third_party/vera20k/src/sim/deploy.rs#L223)和[状态检查](../../../../../third_party/vera20k/src/sim/deploy.rs#L419)说明 DeployTime 本身不授予部署能力。根据原版字段拆出以下互斥特征。

| 特征 | ID | 模型边界 |
|---|---|---|
| 变为建筑 | AMCV、SMCV、PCV、SMIN | DeploysInto 的目标 ID |
| 建筑收起 | GACNST、NACNST、YACNST、YAREFN | UndeploysInto 的目标 ID，仍需对局允许 |
| 步兵 | E1、GGI、DESO、YURI、YURIPR | Deployer，另记 DeployFire，不能统一假定开启持续形态 |
| 简单部署 | SCHP、SCHD | IsSimpleDeployer，另记 DeployToLand |
| 载具触发 | CAOS | DeployFire、非简单部署且无乘员容量 |

上表覆盖 16 个 ID。其余 537 个有定义对象仅表示不匹配以上五类，不能据此否认卸载、入驻等机制。MCV 状态门只复验 death_frame = −1 且 EMP 计数不为正，另有位置、占地、寄生、控制、地道等条件。简单部署方向使用读取整数 ×32 的有符号结果，与建筑 DeployFacing 分开处理。代码不假设部署后必有收益。

## 移动攻击及离散冷却

[目标扫描](../../../../../third_party/vera20k/src/sim/world/techno_ai/target_scan.rs#L698)有被动获取、任务、停机等门槛。CanPassiveAquire 沿用原版拼写。OpportunityFire 只是其中一条分支。已选游戏动作还要通过[载具移动限制 U7–U10](../../../../../third_party/vera20k/src/sim/combat/fire_error.rs#L816)。

| 门 | 返回移动受限的条件 |
|---|---|
| U7 | 存在导航指令且 MobileFire 关闭 |
| U8 | FireWhileMoving 关闭，普通载具检查导航指令，BalloonHover 检查移动器状态 |
| U9 | 导航中且槽位使用 UseSparkParticles 或 UseFireParticles |
| U10 | 导航中且原版对象存在时空状态 |

静态扫描假设正在导航并移动。U10 用当前槽位 Temporal 作风险代理，真实检查依赖运行时状态。142 个载具槽位中 131 通过局部门、6 个未定义、U8 受限 1 个、U9 与 U10 各 2 个。DISK 的普通槽通过，副槽命中 U8。FV 在不同乘员槽之间结果不同。传入合法目标、自动获取、朝向、距离、冷却和弹药都未由 pass 保证。步兵、专属空军类和建筑没有套用载具门。

用一组有序、不重叠的半开时间窗 [a,b) 代表所有条件同时成立的帧。已有可用时刻 r，周期 p，首次时刻 t = max(a,r)。若 t ≥ b，保留 r；否则计 1 + floor((b−1−t)/p) 次，新的 r 为 t + 次数 × p。窗口断开不重置冷却。部署造成的时间损耗记作没有可用时刻的区间。

下表仅用原版槽位 nominal_hp_per_cycle 和 ROF，假设 Armor 为 none、目标始终合法且不封顶。窗口和部署时延为合成输入，不代表引擎实测动作帧。HP 是理论总量，不能直接解释成击毁或实际收益。

| 情形 | 时间窗 | 周期次数 | 名义 HP |
|---|---|---:|---:|
| E1 普通槽 | [0,90) | 5 | 75 |
| E1 部署假定延迟 15 帧，副槽 | [15,90) | 5 | 125 |
| E1 部署假定延迟 75 帧，副槽 | [75,90) | 1 | 25 |
| MTNK 全程满足条件 | [0,150) | 3 | 48.75 |
| MTNK 短暂停 | [0,40) 和 [55,150) | 3 | 48.75 |
| MTNK 长暂停 | [0,40) 和 [100,150) | 2 | 32.5 |

## 复验覆盖

离线读取 third_party/vera20k/tools 的原生参考样本，以下共 85 个匹配，0 个不符。发现差异时输出样本 ID 与期望、实际并返回非零。未重新运行游戏，未覆盖整条行军、落地动画、部署结束帧或自动行动时序。

| 参考数据 | 匹配 | 核对字段 |
|---|---:|---|
| spatial_oracle/base_defense_response.json | 27 | speed_history 每次读取后的 MTNK 原生速度 |
| spatial_oracle/foot_speed_owner.json | 25 | 速度比例限幅或其双精度位型 |
| mcv_deploy_oracle.json | 7 | deploy_admission 仅状态门 |
| spatial_oracle/unit_simple_deploy.json | 13 | readers.deploy_dir 原始方向转换 |
| spatial_oracle/fire_error.json | 13 | U7–U10 命名的正例和反例返回码 |
