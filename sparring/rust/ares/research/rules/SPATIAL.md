# 建筑位置、占地、通行与遮挡

本轮证据限定在原版规则、原版美术定义、已有参考样本和本地 VERA20K 模拟层。重建正式地图时应优先使用引擎导出的生效字段。原版 INI 与生成的 JSON 不提交。

## 复现

在 RA Arena 根目录执行。

```powershell
New-Item -ItemType Directory -Force runtime/ares/rules | Out-Null
python -B sparring/rust/ares/research/rules/spatial.py ini/rulesmd.ini ini/artmd.ini third_party/vera20k/tools | Set-Content -Encoding utf8 runtime/ares/rules/spatial.json
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_spatial.py -v
```

[模拟层复验入口](../verification/README.md)说明如何构建并指定 $sim 和准备本机零售数据。缺少资源时必须报告未验证，不能把提前返回计为通过。

```powershell
$env:RA2_DIR = (Resolve-Path runtime/yr).Path
$env:VERA20K_REQUIRE_RETAIL_INI = "1"
$env:VERA20K_REQUIRE_RETAIL_ASSETS = "1"
& $sim --include-ignored 'build_site::tests::' 'line_of_fire::tests::' 'solid_building' 'production_tech::footprint_tests::' 'building_navigation_matches_all_native_dispatch' 'constructor_side_admission_matches_original_foot_receiver' --test-threads=1
```

## 建造与通行要用两张掩码

规则按 BuildingTypes 登记 ID 查询，对应美术节取 Image，缺省用自身 ID。原版 402 个去重 ID 中 395 个可直接取得支持的 Foundation。CASYDN01、CATIME、CALA02、CALOND02 缺规则节。GADUMY 与 GAGREEN 分别引用 NTIRON 和 null。CACITY02 的 5x4 不在原版固定表。研究脚本对七种情况保留未知，[引擎固定表](../../../../../third_party/vera20k/src/rules/foundation.rs#L444)另有 1x1 默认回退。Rust 接入时记录实际生效值和来源，不静默接受任意矩形。

1. 定位使用逻辑格。游戏界面光标变建造起点时，各维减 floor((max(1,尺寸)−1)/2)，按 16 位回绕。4 格宽只减 1。PLACE 已带起点，不再转换。建筑导航点、停靠点、渲染位置另算，不得用作起点。
2. 令占地 O = 原点 + Foundation 偏移集。原版矩形按行枚举，3x3Refinery 缺 (2,1)，0x0 为空。原版 GAREFN 和 NAREFN 实际用 4x3，不能按名称猜尺寸。
3. [移动阻挡](../../../../../third_party/vera20k/src/sim/base/sim_geo.rs#L683)在 Bib 关闭时为 O，开启时为 {p∈O | p+(1,0)∈O}。GAWEAP、NAWEAP、YAWEAP 为 5x3，占地 15、地面阻挡 12。GAREFN、NAREFN 占地 12、阻挡 9。这五种建筑的东边缘仍参与建造检测。障碍物、车辆等其他因素仍可令该通道不可用。
4. [普通选址](../../../../../third_party/vera20k/src/sim/build_site.rs#L220)至少要求非零原点且完整占地通过各格检查。脚本 plain_site 仅预筛。水上建筑、原墙修复、门、升级、PlaceAnywhere、多格铺设、可驱散单位等按引擎另判。
5. [建造范围](../../../../../third_party/vera20k/src/sim/production/production_placement.rs#L1328)按待放建筑的声明矩形 R 和 Adjacent 值 A 判断。要求 A 非负，有至少一个有效提供者真实地面占格 p 使 1 ≤ d∞(p,R) ≤ A+1。不能只比较建筑中心。提供者需满足归属、存活、BaseNormal、交付状态、盟友选项与该格第一地面建筑等条件，adjacent 函数要求调用方预先过滤。
6. 原版 12 个地类取 Foot、Track、Wheel、Float、Hover、Amphibious、FloatBeach 的正倍率。脚本四邻接 Dijkstra 用代价 1/倍率，未知或非正不通。这是**比较位置的启发式**，不模拟引擎寻路、演算帧、转向、坡地、动态避让与桥面分层。不可达只表示该简图未通。

合成对照固定 10×5 的 Clear 地图，GAWEAP 起点从 (3,2) 改为 (3,1)，从 (1,3) 到 (10,3) 路径代价从 13 降至 11。沿 x=7 从 y=1 到 5 都为 4。误用完整地基当阻挡则前者变成 6，后者误判无路。此例只比较位置，不证明游戏允许在两个位置建造。

## 遮挡与通行独立

- [原版 InRange 路径检查](../../../../../third_party/vera20k/src/sim/combat/line_of_fire.rs#L18)在 SubjectToCliffs 或 SubjectToWalls 开启时执行。普通建筑占格本身不会触发此门。不能从这个结论外推实际飞行碰撞、视野、驻军或任意游戏效果。
- 采样步数为起终格的 Chebyshev 距离，取 XYZ 带符号整数差除步数，向零截断，坐标按 32 位回绕。从起点开始，采样步数次。有效高度较上一格上升至少四级且高于起点才触发悬崖条件。墙条件排除目标格和从高处向低处的情形。原版 AlliedWallTransparency=no。脚本仅处理固定网格、预解析高度与普通墙，不含桥锚、联盟透明、地图哑格副作用及可破坏墙的二次许可，输出的 first_cell 不能直接当最终拒绝。
- 引擎的 Ares 扩展模式另有 SubjectToBuildings 和 SolidHeight 检查。这里的 Ares 扩展与同名陪练无关。不能将扩展模式下的实心建筑结论移植到原版。

## 验证范围及 Rust 接入

| 证据 | 运行结果 |
|---|---|
| spatial_oracle/placement_render.json | 27 光标原点、22 尺寸均相符。初版把 −1、−2 展示为 65535、65534，现按 i16 输出并保留两个用例 |
| projectile_oracle/line_walk_vectors.json | 12 行全程 XYZ 与 12 个首阻挡均相符。两组指标共用同一批输入 |
| 合成测试 | 6 项通过，覆盖形状、Bib、建设环、路径重开、跨层语义和有符号回绕 |
| 模拟层 | 强制零售样本首轮 17/18，唯一缺本机 INI 的 retail_blocking_cells_match_the_set_rule 在补齐临时原版配置后单独复验通过。包含扩展模式专用用例，两种模式分开解释 |

Rust 侧建议分别缓存静态地基偏移、地面阻挡偏移、有效基地提供者、分层地形和遮挡查询，缓存键含地图与规则哈希。动态层按建筑实例增删维护引用计数，变形、出售、重建和归属变化使受影响区域失效。预算紧张先用近似代价排名，再以引擎合法候选复核。未知数据不可直接判为开阔地或永久封锁。
