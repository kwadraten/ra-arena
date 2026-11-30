# 原生 YR 文件桥

`ArenaBridge.dll` 是私有比赛用的 x86 SyringeEx 扩展。Arena 只加载已验证的 YR 1.001 `gamemd.exe`（4,813,072 字节、CRC32 `54CC0A13`），不支持鸿图/官方线上房间。不创建端口、不提供内存或通用事件接口。

## 构建

需要 Visual Studio 18 Build Tools（VC x86、Windows SDK）。本机本项目内已有以下头文件；在其他机器上可获取公开的 YRpp：

```powershell
git clone https://github.com/Phobos-developers/YRpp runtime\yrpp
git -C runtime\yrpp checkout 9c348736f6dd783db1f123080d97d71ad1f48871
cmd /d /c native\build.cmd
```

输出 `runtime\native\ArenaBridge.dll`。.NET Arena 为每次运行保留一份桥接快照，仅在 Arena 启动的原生实例中通过 `-i=ArenaBridge.dll` 显式加载。不需要复制到原游戏或鸿图安装目录。

## 引擎内边界

- 在 `Main_Loop` 的原生游戏帧读取本席 `HouseClass::CurrentPlayer`。列出本席可操控对象和原生候选。C# 再分配席位别名。
- 移动保留小范围候选，也可参数化指向任意当前可见的可玩格；采矿仍枚举附近候选。桥重新检查归属、可操控性、可见性和原生光标，只调用同步事件的生产者。
- `arena-rich.flag` 只增加本席房屋与对象、以及本席可见地形。C# Arena 同时建 `arena-sdk.flag` 开启当前生产队列、建造动作和[保守敌军投影](VISIBILITY.md)。不输出地址、不展开黑幕、不允许任意引擎事件。
- `win` / `loss` 从本席原生 `HouseClass` 标志读取。Lua 对战仍须双方确认互补胜负；原生遭遇战在核对内置冷酷对手后使用单实例结果。不将“游戏结束但无明确胜负”猜作胜利。

## 可信文件协议

文件仅在每席私有工作目录读写，ASCII TSV，末尾必须有换行。`arena-command.txt` 由协调器原子发布：

```text
sequence TAB operation TAB subject TAB arg1 TAB arg2
```

每批 1–128 行，序号严格递增。超武沿用五字段，操作为 `superweapon:规则ID`、`subject=0`、两参数为地格（无目标时均为零）。桥验证完整文件后按序处理，每帧至多 8 条且给 `OutList` 保留 16 格；用队列计数变化验证事件插入。遇到余量不足时保留游标，已调用生产者却未入队时按行有限重试。整批消费并移除信箱后才更新 ACK 为最后一条序号；ACK 不表示每条已入队或产生游戏效果。`arena-view.txt` 通过临时文件原子替换：

```text
YR1 TAB engine_frame TAB playing|win|loss|not_ready TAB last_command_sequence
u TAB owned_unit_id TAB cell_x TAB cell_y
a TAB move|attack_move TAB owned_unit_id TAB cell_x TAB cell_y
```

`u` 与 `a` 只在 `playing` 发出；`a` 是下一条可能下达的动作，不是历史命令列表。

`arena-rich.flag` 或 `arena-sdk.flag` 启用下列记录。旧消费者不建 SDK 标记，仍读取旧记录格式：

```text
p TAB credits TAB power_output TAB power_drain
o TAB owned_object_id TAB cell_x TAB cell_y TAB category TAB type_id TAB hp TAB max_hp
t TAB cell_x TAB cell_y TAB land_type
```

- `p`：本席 `HouseClass` 资金（`Balance`）、电力产出与消耗。
- `o`：本席存活、在地图、非 limbo 的步兵/载具/建筑/飞机，受输出上限约束。`category` 为 `infantry|vehicle|building|aircraft`，SDK 视图将舰船单列为 `naval`。`owned_object_id` 与 `u` 行同为 `Fetch_ID`；`type_id` 为类型 ID 清洗后的可打印 ASCII token（非空白字符原样，其余替换为 `_`，最长 23）；`hp`/`max_hp` 为 `Health` 与类型 `Strength`。`o` 不要求可选中或可命令。
- `t`：仅对本席“当前可见”的格（不黑幕且不雾战，与引擎渲染读取的同一逐席可见位；不从可达性/寻路推断可见性）报告引擎 `LandType`（0..11；越界值跳过）。每个 map bounds 内的格最多一条，天然去重，上限 4096 条并按视图缓冲裁剪。
- 在 YR1 v6 中，新控制器用席位目录的 `arena-gems.flag` 请求彩矿标识。地形扫描及可见性证明两条路径都在排除黑幕、雾、裂缝产生器覆盖格之后，对 `LandType == 5 && GetContainedTiberiumIndex() == 1` 写 `t TAB x TAB y TAB 5 TAB gems`。其他格、旧控制器和仅开启 rich 的视图仍是四列；不输出储量、规则价格或原始资源索引。`online` 仅在当前控制会话内持有该标记，无需手动创建。

有 `arena-sdk.flag` 时出现以下扩展记录。内部的对象或类型索引不会转发给 Lua：

```text
v TAB 6
s TAB opponent_houses TAB nonhuman_hard_houses
q TAB category TAB type_id TAB progress TAB state TAB queued
e TAB seen_object_id TAB x TAB y TAB category TAB type_id TAB health_percent
n TAB seen_neutral_building_id TAB x TAB y TAB building TAB type_id TAB health_percent
a TAB operation TAB subject TAB arg1 TAB arg2 [TAB type_id [TAB category]]
c TAB actor_id TAB operation[,operation...]
w TAB type_id TAB cell|none
```

`v` 紧随表头，非对局状态也带版本但无玩家状态。`s` 只在引擎的遭遇战模式出现，仅用于裁判核对对手；不发给 bot。`c` 是参数形状能力，不保证某个目标合法。原生操作的内部日志也不发给 bot。使用者应通过 [Lua SDK](../docs/lua.md) 接入，而不是操作 mailbox。

SDK v3 的强制攻击走原生修饰键光标及点击路径，不向操作系统发送输入。`arena_special.h` 在两席上以同一规则拦截实际发生的自偷、友方时空冷冻；移动和建造另外使用原生可玩区域检查。Lua 没有回收建造厂、队列路径点或通用事件权限。

SDK v4 增加 `board`、`unload`、`repair_vehicle`。运输只使用本方可见单位和原版上车／卸载条件，不枚举乘员的原始对象。维修 IFV 的本方 `o` 行末可多一个 `repair` 字段；只有维修武器能对本方受损载具下达维修动作。

`arena_policy.h` 是桥所使用的纯规则层，可用 Catch2 独立测试。游戏回调寄存器、光标和同步执行需要另外跑 [原生对局验收](../docs/lua.md#实机验收)。

```powershell
cmd /d /c native\tests\run.cmd
```

首次运行由 CMake 下载固定版本的 Catch2 3.8.1，随后通过 CTest 执行；不加载游戏或原生 DLL。
