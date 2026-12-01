# 原生生产与建造桥

`arena_production.h` 通过 `arena-sdk.flag` 启用。它只为 `HouseClass::CurrentPlayer` 开放原生侧栏、部署及建筑操作。外置 bot 不接触引擎数组、指针或通用事件。

## 观察和命令

- `q`: `category, typeCode, progress, state, queuedCount`。读取本方普通建筑、防御建筑、步兵、车辆、飞机、舰船六条主队列。`typeCode` 为规则 ID（如 `GAPOWR`），不是内部索引。进度为 `0..100`；`queued` 单列排队但尚未开工的型号，计数不包含在制品。
- 生产操作的 `subject` 为内部类别，`arg1` 为型号索引，`arg2` 是舰船队列标志。只有舰船单位使用该标志；造船厂本身仍从基地的建筑队列建造。
- `place` 的 `subject` 是已完成建筑的型号索引，`arg1/arg2` 是地基左上格。`deploy`、`repair`、`sell` 只接受本方对象，两个参数均为零。
- `a` 行末的 `typeCode/category` 是 进程协议投影用的公开标签，不是命令参数。

## 引擎校验

| 操作 | 原生路径 |
| --- | --- |
| `produce` | `CanBuild`、本方有对应工厂、建筑队列空闲；走 `EventType::Produce` |
| `hold` / `resume` / `cancel` | 检查对应在制品或排队项，走 `Suspend` / `Produce` / `Abandon`；资金暂停由引擎自动恢复 |
| `place` | 成品归本方，地基格全部可见，`PassesProximityCheck` 与 `CanPlaceHere` 通过，再发 `Place` |
| `deploy` | 本方可控。基地车地基须可见，车辆所在格之外的地基格通过 `CanThisExistHere`；车辆所在格由同步的原生 `Deploy` 事件最终检查。其他单位依赖 `CanDeployNow` |
| `repair` / `sell` | 检查本方建筑、受损/可修理或可出售状态，走 `ClickedEvent` |

每个完成品最多列 128 个落地点。普通建筑在本方建筑周围分配候选，多基地时轮换扫描起点；规则允许远程放置的建筑在当前可见地图上查找。合法性仍由引擎核对，候选不保证穷举，也不保证执行时环境未改变。

原生路径依据固定版本 YRpp、Phobos 的 `Hooks.Placing.cpp` 和 `Hooks.DeploysInto.cpp` 核对。后者记录了原版“部署光标”会临时改变单位占用，故不能为生成 bot 候选反复调用该光标逻辑。实机验收结果见 [兼容后端文档](../docs/cncnet.md)。
## P5c 信箱与工厂操作

YR1 v6 保留现有五字段生产订单和 `q`／`a` 的数字索引编码；外置 bot 仍只见类型 ID 和生产类别。每批最多 128 条，同一生产类别每步只准一条。`set_rally` 和 `primary_factory` 由建筑的 `c` 行授权，前者要求可出厂的本方工厂与当前可见目标格，后者要求尚非主工厂；桥再次检查建造/出售状态。两者使用原版同步生产者，不直接写集结或主工厂字段。批次 ACK 和 `OutList` 入队不等于出厂或抵达集结点。
