# 从原版地图到开局空间决策

地图提供的第一层信息是资源分布、起点关系和科技建筑。第二层是按单位类型求可达性、狭口、桥梁和行进时间。第三层是在场建筑、部队、交战和矿量变化。当前版本完成了第一层的一部分，第二层在普通观测上有近似探索算法，第三层仅核对本席可见目标。

## 获取底图

从 RA Arena 根目录运行，要求自备零售素材。读取本机 MIX 使用仓库已有的离线 mix_reader，Rust 不链接引擎。输出只放在本地，不能提交。命令写新文件，不覆盖旧文件。

```powershell
New-Item -ItemType Directory -Force runtime/ares/rules | Out-Null
python -B sparring/rust/ares/research/rules/atlas.py runtime/yr/multimd.mix --entry XMP32S8.MAP --seats 0 6 --out runtime/ares/rules/ice.json
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_atlas.py
```

也可直接传独立 MAP 文件路径并省略 --entry。初版只支持原版 OverlayTypes 注册顺序和分块 LCW OverlayPack。只认 TIB、GEM 前缀。自定义注册表拒绝解析。按地图 Waypoints 的 y×1000+x 解码，核对[四图出生点](../../../../../docs/evaluation.md)。按 Structures 读取八类候选，不假定全部中立或当前可占领。进入执行层仍需本步合法候选。只读初始资源格种类，没有将资源格数乘以固定金额，也没有将成片资源当成可采净收入。

| 地图与席位 | 矿格 | 宝石格 | 四邻矿区数 | 科技目标 | 距离接近的资源格 |
|---|---:|---:|---:|---:|---:|
| PCOFDUNE 0/1 | 266 | 45 | 7 | 5 | 15 |
| XHAILMARY 0/1 | 229 | 39 | 5 | 12 | 23 |
| TOUROFEGYPT 1/4 | 914 | 112 | 16 | 0 | 89 |
| XMP32S8 0/6 | 1237 | 251 | 27 | 0 | 143 |

矿区以四邻连通分组，取距质心最近的实际矿格。资源归属估计采用距各指定起点的切比雪夫距离，最近两点距离差不超过 3 格划入潜在争夺区。阈值仅为调查假设。未排除不可达、边界外和耗尽的矿格。矿格分组不包含引擎资源再生与地图覆盖后的产值。沙丘有四口油井和一座科技机场，万福玛利亚有十二口油井。建筑的机制另见 [BUILDINGS](BUILDINGS.md)。

## 运行时与限制

普通模式读取公开地形采样和 exploredTerrain，保留已知地形。用四邻洪泛求从基地附近能到达的探索边界。过滤未知、水域、岩石与墙等地格，粗略估计地面通行，不考虑高度差、真实桥面、移动类别、临时障碍和完整建筑足迹。横向分槽只检查目标格，狭口可能重叠。详见[空间规则研究](SPATIAL.md)。未知格不会作为已探明通路，启用静态输入后另允许将已核对的出生点作为战略目的地。

主办方可信本地实验可显式传 `--atlas FILE MAPSHA-RULESSHA`。两个小写 SHA-256 来自同一次地图解析的 source、rules。开局对照工具从本机原版包逐图生成新文件，校验 schema、摘要标签、坐标范围和本方出生点。出错直接拒绝，普通模式无外部文件依赖。科技和资源格用于侦察，无可见矿格时矿区代表点用于矿场选址，其他席位起点用于预判推进方向。并未获取敌方实时视野。

摘要核对只防止误配标签。普通 exe 协议不提供可独立验证的原始地图摘要，地图重名覆盖与同起点的伪造文件无法仅靠当前客户端排除。overrides 是同名节清单，包含登记和房屋信息，不能代表生效规则差异。尚需引擎输出地块高度、地形类型、规则合并后的有效值和全套版本指纹，再作为长期缓存依据。当前每局重建，禁止用于正式排名。

## 成对验收

构建 fast 版后从仓库根目录运行，每个输出目录需不存在。各组 20 场，两席分别为编号 i 与 i+5，i 从 0 至 4。双方使用同一种信息模式。可用 --map PCOFDUNE.MAP --pair 1 快速复测一组。--jobs 只控制同时启动的裁判数。

```powershell
python -B sparring/rust/ares/research/verification/openings.py --out runs/ares-public --jobs 2
python -B sparring/rust/ares/research/verification/openings.py --out runs/ares-static --jobs 2 --atlas
python -B sparring/rust/ares/research/verification/compare_openings.py runs/ares-public runs/ares-static
```

每席记录首次看到基地、电厂、矿场、矿车或奴隶、生产队列、余额上升和重工的帧。矿车交给引擎默认采集。余额上升可能含油井奖金，不能单独证明矿车卸货。armor 按看到 MTNK、HTNK 或 LTNK 统计，contact 为可见敌方非空。capture_observed 是曾提交占领后目标同类同格出现在己方建筑中，尚无唯一对象归因。比较工具要求两组的裁判配置、bot 摘要、主机版本和每轮地图规则哈希一致。不同座位存在关联，只有一个种子，不能用来估计胜率或宣称因果效应。
