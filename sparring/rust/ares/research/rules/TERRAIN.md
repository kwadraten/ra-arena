# 从原版地图提取地面候选格

在 RA Arena 根目录运行下列命令。原版资源和生成物只留在本机。默认取 runtime/yr/multimd.mix 及本机 ini，用 VERA20K 随附的离线 MIX 读取器处理档案，不链接引擎。缺档案或缺 TMP 会显式失败。用户地图另可指定 `--map 路径`，MIX 另加 `--entry 名称.MAP`，整套配置可用 `--ini 目录`。检查脚本专用于默认四图。

~~~powershell
python -B sparring/rust/ares/research/rules/terrain.py
python -B sparring/rust/ares/research/rules/check_terrain.py
python -B -m unittest discover -s sparring/rust/ares/research/rules -p test_terrain.py
~~~

runtime/ares/terrain/大写文件名.MAP.json 使用 schema=1。source、rules、art_sha256、theater_sha256 均为原始字节小写 SHA-256，依次对应地图、rulesmd.ini、artmd.ini、对应的 *md.ini 战区表。theater 为战区大写名，tiles_sha256 为实际使用的去重 TMP 按大写文件名排序，逐个将 ASCII 名、一个零字节、32 字节内容摘要拼接后取 SHA-256。配置或素材变动要重新生成，导入方至少核验 schema、source 和 rules，不能仅凭文件名复用。

rows 按 y、x 升序。每行 [y,x,n,flags,z] 覆盖 [x,x+n)，同行相同 flags 和 z 的连续格合并。无记录就是未知。z_model 为 IsoMapPack5.ground，z 始终是地面原始层高，桥面高度没有编码。位 1、2、4、8、16、32、64 分别代表履带候选、建筑候选、水、桥标识、疑似遮挡、未知、步兵候选。检测道路取 flags & 1，建筑应遍历完整基础格并查实时占用、相邻和当前放置选项。不要把遮挡位解释为视线或命中裁定。

依据 [地图记录](../../../../../third_party/vera20k/src/map/map_file.rs)、[战区注册表](../../../../../third_party/vera20k/src/map/theater.rs)、[地块类型表](../../../../../third_party/vera20k/src/rules/terrain_rules.rs) 和 [地形解析](../../../../../third_party/vera20k/src/map/resolved_terrain/build.rs)。LZO1X 解出每格 11 字节。按战区 TileSet 顺序找到 TMP，子块偏移加 41、42 读取地表、坡形。负数、越界、65535 取首个清地块。地图同名配置覆盖基础键，按 Track、Foot 正值及 Buildable 筛选。坡上不建造，资源覆盖取 Tiberium，禁建与通行分开。初始建筑采用 art 基础轮廓，未知轮廓只取锚点。Terrain 树木、灯柱、围墙和岩石保守设障，可能误拦可碾压和可毁对象。仅桥覆盖标识置桥位，不展开高桥跨格，不把低桥默认当成可走地面。其他模型也需动态处理桥毁、隧道、出生点清场、坡向、高差、海空单位和迷雾信息。

[几何边界](../../../../../third_party/vera20k/src/map/playfield.rs) 采用 mode=0，LocalSize 规范化后清除区域外的 1、2、64。地图头只支持非负、包含于 Size 的原版格式。未实现高度模式、触发器改边界和模组新增档案优先级。初版用无限精度整数与原生 map_queries.json 有 114/548 个极值反例，改用有符号 16 位坐标和有符号 32 位边界回绕后，全部 548 项几何样本符合。其余模式未用。

|地图|格数|压缩行|履带|建造|水|桥标识|疑似遮挡|
|---|---:|---:|---:|---:|---:|---:|---:|
|PCOFDUNE|8340|1276|3116|2531|3606|6|547|
|XHAILMARY|13311|3129|9657|7712|0|0|812|
|TOUROFEGYPT|8643|1343|6565|5348|80|0|491|
|XMP32S8|19690|3928|13923|10641|0|0|1274|

四图共 49984 格，RLE 重建层高一致，格数均为 (2W−1)H，无未知材质。18 个起点均为 67。3093 格矿均禁建，3072 格有通行位，XHAILMARY 的 20 个和 TOUROFEGYPT 的 1 个在几何区域外。不能据此声称整个寻路和建造判定逐格等价于引擎。

附加验证复用 [CARRIER.md](CARRIER.md) 的 sim 及双 REQUIRE。缺临时 INI 时 3 过 1 初始化失败，具备原版资源重跑 4/4 通过，分别验证边界、离场放置、地形对象和受阻反应。日志在 runtime/ares/rules/terrain-engine-retail.log。

~~~powershell
& $sim --include-ignored map_playfield_matches_native_executable a_ground_terrain_object_jams terrain_blocker_response_preserves the_empty_cell_and_cells_outside
~~~
