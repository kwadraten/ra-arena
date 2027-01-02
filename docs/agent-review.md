# RA Arena 公开自测的赛后 JSON 复盘

C++ 和 WASM 自测共用同一条命令。用当前版本的 RaArena 和 ra-arena-vera 运行公开自测，在原有 `run` 参数中加 `--review`。该开关默认关闭。`RaArena review` 只查询已生成的复盘包。对战内置 AI 可以查全图和统计，其自主指令不在 `--orders` 中。对战 Buro、NexGen、Vanguard 或其他选手的可信二进制时，使用 `--allow-exe-bots --review`。可查询双方已接纳的游戏指令，但不会开放对手的进程日志、原始回复或私有轨迹。`--trace own --trace-bot contestant` 仍只记录[本席决策](trace.md)。复盘只在本局结束、回放逐帧复算并核对结果后发布。比赛期间仍按本席视野决策，SDK、决策间隔与操作预算不变。

开发者可在赛后查看双方处于黑幕中的单位、建筑、生产和经济。保持 `shroud: true` 即可，不需要关闭黑幕。请使用配套的主机（`--version` 含 `postgame-orders-v1`）。引擎对局期间将指令暂存在匿名文件中，对局结束后才输出指令文件。全图快照在赛后复算生成。可信 exe 和无沙箱开发模式没有文件系统隔离，只运行可信程序。

第二赛季包中的 `scrimmage.py` 默认启用复盘。可用 `--no-review` 跳过复算。下例在包根目录执行，每局使用新目录。

~~~bash
python3 scrimmage.py battle native-brutal --waypoints 0 6 --out runs/a
python3 scrimmage.py battle --opponent-exe ./rival --enemy 6 --waypoints 0 6 --swap --out runs/b
bin/arena/RaArena review --run runs/b --round 1 --charts
bin/arena/RaArena review --run runs/b --round 1 --orders --player p2 --from 00:00 --to 02:00
~~~

直接调用裁判时使用以下命令。

~~~powershell
RaArena run --config examples/cpp-vs-brutal.json --out runs/practice --review
RaArena review --run runs/practice --round 1 --frame 317 --area 40,40,80,80
RaArena review --run runs/practice --round 1 --events --from 00:00 --to 02:00 --player p1 --limit 64
RaArena review --run runs/practice --round 1 --stats
RaArena review --run runs/practice --round 1 --charts
RaArena review --run runs/practice --round 1 --time 00:20
RaArena review --run runs/practice --round 1 --time end --player p2 --category building
RaArena review --run runs/practice --round 1 --time 00:20 --area 40,40,80,80
RaArena review --run runs/practice --round 1 --orders --from 00:00 --to 00:20 --player p1
~~~

已有独立复盘包时，把 `--run` 指向含 `review/` 的目录。在该目录运行可省略 `--run`。每次成功查询只向标准输出写一个 JSON 对象。查询已有采样点、事件、指令或统计无需游戏资源。未采样的精确帧需要原始对局文件和匹配的运行环境。轮次按本次自测编号选择。`p1`、`p2` 等指当前局座次，换边后会变。`MM:SS` 按回放 `hz` 换算，分钟可超过 59。

## 按需查看带标注的游戏画面

自测不会自动出图。模型可以先从 `--events` 找到损失发生的帧和格坐标，再对比事发前后的画面。也可以直接使用已完成的 VERA20K 自测回放，无需生成复盘包、trace 或视频。

在仓库根目录按[观战器说明](vera-viewer.md)构建当前版本的 viewer，准备同版本游戏素材、可用的图形设备和带 FreeType 的 Pillow 10.1 以上版本。离屏渲染仍需满足 viewer 的运行条件。

```bash
python -m pip install "Pillow>=10.1"
python tools/render-frames.py --replay runs/practice/replays/round-1.json --frame 317 450 900 --cell 39 82 --zoom 1.2 --out runs/practice/base
```

按实际对局替换帧号和中心格。省略 `--cell X Y` 时镜头对准 P1 出生点。`--zoom` 默认 1，范围 0.5 到 4，数值越大看得越近。地图边缘的镜头受游戏自身限制。可用 `--viewer` 指定观战器程序，素材目录依次取 `--game`、`RA_ARENA_GAME_DIR`、`RA2_DIR`、`arena.local.json` 的 `gameDir`。

每次指定新的输出目录。工具按帧号升序去重，在同一回放会话中逐个定位并校验，保留原版侧栏和小地图。打开 `frame-00000317.png` 等图片查看对应帧。左上角显示模拟帧、按回放频率换算的时间、镜头目标和缩放。对象旁标出席位、类型、当前 HP 和地图格。密集处会省略重叠标注，`index.json` 仍列出视窗内的投影对象及其坐标，可据此放大局部。旧 viewer 缺少类型字段时只显示 Unit 或 Building。

图像来自赛后全图观察者视角，可能包含对局中本席无法看到的信息。判断 bot 当时能否发现目标，应核对[本席观测](trace.md)。

## 生产时间线

在仓库或第二赛季包根目录运行 `python examples/cpp-sdk/review.py --run runs/a --round 1 --player p2`。独立 SDK 包中直接运行 `python review.py` 并传同样参数。省略 `--player` 可对照各席。工具只需已生成的复盘包，会核对快照摘要。内置 AI 同样适用。

`timeline` 保留首尾采样及生产、损失或队列发生变化的采样。`produced` 为上次采样以来各类型新增的生产数，`lost` 为新增单位和建筑损失总数，`queue` 为当前队列按类型的计数，`credits` 为当前资金。时间为观察到变化的采样时刻，采样间启动又取消的生产可能看不到。

## 快照

`--time` 返回不晚于指定时刻的最近全图快照。采样点包括开局、每 10 秒和终局。`requestedFrame` 是请求帧，`frame` 是实际帧。超过终局的时间会报错，取终局用 `--time end`。

- `players` 按席位列出资金 `credits`、电力 `power`（供给、消耗）、生产队列 `production`（类别、类型、状态、进度百分比）、超武剩余逻辑帧 `superweaponFrames` 与场上对象 `objects`。队列中排队的每一件产品占一行。
- `objects` 每行是 `[类型,x,y,血量百分比,等级,类别]`。血量以 5% 为一档，等级 0、1、3 分别为新兵、老兵、精英。只列出各席在场对象，不展开运输载荷、地下单位和内部占位对象。对象没有跨快照编号，数组顺序也不表示身份。
- `resources` 每行是 `[x,y,ore或gems]`。`--area x1,y1,x2,y2` 按格筛选对象和资源，包含边界。`--category infantry|vehicle|naval|aircraft|building` 只列相应类别的对象，省略资源。`--player p2` 只返回指定席位的状态。

## 精确帧与击毁事件

v2 快照的 `projectiles` 是该帧全图可绘制投射体的 `[x,y,z]` 数组，每格 256 个坐标单位，精度为 16 个单位。每帧独立排序，不保存身份、弹道或目标。`--area` 使用格坐标，`--category` 省略投射体。`--player` 只筛选有归属的玩家数据，资源和匿名点仍按全图处理。

`--frame N` 精确读取决策前的状态。如果不是已有采样点，需要同轮原始回放、房间配置、游戏资源和匹配的主机，可通过 `RA_ARENA_GAME_DIR` 与 `RA_ARENA_VERA_HOST` 指定。旧版包仍能查询原采样点，缺失帧不会取整。

`--events` 读取由索引摘要校验的 `events.jsonl`。按 `frame` 和帧内 `sequence` 排序。帧 F 的事件发生在快照 F 之后、下一帧快照之前。`player`、`type`、`category`、`cell` 描述受害者。原因 `cause` 仅含关系、当时能识别的来源类型和效果类别。隐藏或无法确认的来源用 `unknown`，不提供攻击者编号、位置或内部伤害参数。允许根据全图快照自行推断。出售建筑和换主回调不算击毁。

`--from` 包含起点，`--to` 排除终点，省略时覆盖全局。按受害者使用 `--player`、`--category` 和 `--area`。每页默认 128 条，`--limit` 最大 512，下一页使用返回的 `nextOffset` 作为 `--offset`。

## 操作

`--orders --from MM:SS` 默认查询随后 10 秒，`--to MM:SS` 指定结束时间。按下单帧筛选，包含起点，不包含终点。支持 `--player` 和 `--kind`，例如 `force_attack_cell`、`force_attack_target`、`attack`、`attack_move`、`march`、`place`。每页默认 128 条，用 `--limit 1` 到 `--limit 512` 调整。下一页沿用筛选条件并传 `--offset`，值取上页 `nextOffset`，空值表示已结束。

记录包含 `issuedFrame`、`executeFrame`、`player`、从零开始的 `batchIndex`、`kind` 和 `status`。按指令需要给出 `actor`、`target`、产品或超武 `type`。对象仅描述下单时的所属席位、类型和坐标。战略移动目标经过调整时，`target.cell` 仍是请求坐标，`commandCell` 为提交给引擎的坐标。`admitted` 表示引擎已接纳，不能据此断定操作成功、单位到达或发生伤害。同帧不同席位的显示次序没有先后手含义。

只显示实际接纳的玩家指令。内置 AI 的自主行为没有对应的 Arena 下单流，`coverage` 显示 `unavailable`。多次单点移动保持为独立操作。`march_path` 和 `attack_march_path` 各记一条，`waypoints` 按提交顺序包含首点及全部计划点。`executeFrame` 为首点执行帧，`scheduledCommitFrame` 是计划提交的预定帧。对局可能在提交前结束。判断实际转向或抵达需要结合后续观测。

## 统计

`--stats` 提供局长、结果和胜方席位。击毁、损失、生产数沿用引擎结算计数，建筑易手可计入战损，不计分类型不计入生产。`producedByType` 按类型汇总。`spent` 是引擎支出，`netInflows` 为资金相对开局的变化加支出增量，包含退款、资金转移等调整，不能当作纯采矿收入。`peakSampledUnits` 取快照中的最高在场单位数。`orders` 按接纳的 Arena 指令计数，多单位展开后逐条计入，排除等待和自动出厂。`apm` 用该数除以对局分钟数，内置 AI 不给出此值。

`--charts` 默认每 30 秒列出各席资金、净流入、支出、场上部队与建筑的基础造价之和、累计击毁和损失数量，并补终局采样。所有输出均为数据，不包含复盘结论。

## 使用范围

仅适用于公开非排名 VERA 自测。显式隐藏席位（`hidden: true`）、排名赛、混合资格评测和未验证目标场景不能启用。未完成、未通过校验或未启用复盘的旧对局没有可查询的复盘包。旧引擎回放可能把对象强攻与普通攻击合并，不能可靠恢复下单意图。
