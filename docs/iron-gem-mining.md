# Iron：原版 YR 彩矿与矿车脱困

原版资源类型 1（`Cruentus`）是彩矿。当前席位看见的彩矿在 Lua 中是 `cell.kind == 5 and cell.gems == true`。没有细分的旧桥仍可用 `kind == 5` 找矿；协商后的 VERA 主机与新版 YR 桥一样输出 `gems` 标记（见"VERA 彩矿投影"）。`harvest` 候选证明有矿，不能证明是彩矿。Iron 把矿格记在坐标上；重新观察到普通矿或空格时，覆盖或移除旧情报。

矿厂按矿块分布、距离、彩矿比例和已观察到的反装甲火力选址；矿车在合法采矿候选中愿为彩矿多走约 8 格，但不会为远矿或被封锁的直线路径放弃安全近矿。路径风险是估计，不是读取引擎寻路。

**停滞恢复。** 原版桥仅在特定方向和半径枚举采矿候选。苏军／盟军矿车长达 360 帧未变格、同期未收新令、本格非已知矿、且没有 `harvest` 候选时，才从本步实际 `move` 候选中选一步靠近已知安全矿格。没有安全目标或没有进展的走法就等待。到达自发脱困步的终点后可续走；一旦接近途中出现安全 `harvest` 候选就交回原生采矿任务。普通矿车行程不因此打断；尤里的奴隶矿车沿用部署逻辑。

## VERA 彩矿投影（`terrain-gems` 协商）

VERA 主机用 vera20k-core 的公开查询 `tiberium_cell_view` 判定可见格：overlay 解析为 tiberium 槽位 1 即彩矿，等价于原版桥的 `GetContainedTiberiumIndex() == 1`。只在该格已通过本席可见性检查且 `land == 5` 时追加 `\tgems`；不输出储量、价值或价格，也不投影黑幕／雾中的格子——不比玩家在原版里看到的更多。Lua 侧无需改动：`TerrainCell.Gems` 沿用 YR 桥的同一字段，`cell.gems == true` 在两个引擎一致。

能力经启动协商，新旧组合都不出错：

- 主机 `--version` 含 `terrain-gems` 才表示支持。Arena 只在看到该标记后写 `terrainGems: true` 配置键；旧主机的严格 serde 拒绝未知键，所以看不到标记就不写。
- 旧主机＋新客户端：无标记→不写键→主机输出四列，新解析器按未协商处理。
- 新主机＋旧客户端：旧客户端不写键→`terrainGems` 缺省为关→主机输出四列。
- 新主机＋新客户端：协商成功→主机对可见彩矿格输出 `t x y 5 gems`；解析器仅在本次协商且 `v\t6` 时接受该列，未协商的 VR1 流带 `gems` 判为非法。

VERA 主机随 `cargo build --release --locked -p ra-arena-vera` 更新；不更新主机时 Arena 自动回退四列，新旧不必同时发布。

## 部署与复验（Windows x64）

```powershell
native\build.cmd Release
dotnet build dotnet/Arena -c Release
dotnet publish dotnet/LuaBotWorker -c Release -r win-x64 -o runtime/lua-workers/win-x64
$arena = 'dotnet/Arena/bin/Release/net8.0/RaArena.dll'
$worker = 'runtime/lua-workers/win-x64/LuaBotWorker.exe'
dotnet $arena self-test
foreach ($case in 'iron-gem-fields','iron-gem-harvest','iron-stranded-miner') {
    python tools/mock-lua.py bots/iron "tools/mock-scenarios/$case.json" --arena-dll $arena
    python tools/mock-lua.py bots/iron "tools/mock-scenarios/$case.json" --worker-exe $worker
}
```

同时分发新版 `ArenaBridge.dll`、Arena 和所选 worker。JIT 使用 Arena 自身；AOT 若在 Arena 同目录也有 `LuaBotWorker.exe`，须更新该副本（优先于 `runtime/lua-workers/win-x64`）。原版比赛由编排器自动部署桥，单席安装见 [CnCNet 单席说明](cncnet-online.md#安装和运行)：对干净的专用副本执行 `online --install`，`--bot bots/iron` 可直接载入多文件源码。旧安装应保留回执，使用 `--restore` 或另建干净副本，不直接覆盖受校验的 DLL。

## 验证证据

- JIT 与 win-x64 Native AOT 使用同一组 25 个逐步断言。停滞案例从第 7002 帧的 `(94,56)` 开始：第 7386 帧选 `move (94,61)`；到点后第 7514 帧续走；第 7546 帧首次出现可用 `harvest` 时选 `(94,68)`。途中不重复下令，站在矿格上、矿路都被覆盖时也不发脱困令。
- 原版 YR 1.001 隔离单席遭遇战：在 `runtime/reference-map.dat` 的测试副本上把起点 0 改为 `91095`，保留原版矿层和战争迷雾，以新版桥、Arena、AOT 运行 12 秒。house 0 做了 8 次决策，到第 245 帧按时限停止；末份 `arena-view.txt` 有 10 个彩矿格，包括 `(92,91)`，与地图的 `GEM02` 相符。该短局验证投影，采矿脱困的动作序列由上述 mock 验证。
- 在同一安装使用旧 Arena／JIT 驱动新版桥和 Iron 源码，达到第 282 帧、9 次决策，无解析错误。末份视图有 13 条四列资源记录，零条扩展记录；同一已知彩矿格 `(92,91)` 输出为 `t TAB 92 TAB 91 TAB 5`。
- VERA 主机零售复验（`cargo test -p ra-arena-vera --test retail terrain_gems -- --ignored`，需 `RA2_DIR`）：示例图 `XMP02T2.MAP` 全图 59 个彩矿格；未协商视图保持四列；派侦察兵揭露一个彩矿格后，协商视图该格输出 `t x y 5 gems`，未协商视图同格为 `t x y 5`，且所有带 `gems` 的行都与模拟查询一致。主机库测试另覆盖 `terrainGems` 缺省关闭与空世界不输出。
- .NET 自测覆盖解析闸门：协商的 VR1 接受 `t x y 5 gems`；未协商、`kind != 5`、未知第五列或 `v\t5` 均拒绝。假 VERA 主机全流程回归不变。
