# P5b 实机验收状态

此处区分实机效果、只读合法性判定与已知光标差异。零售测试在临时地图或测试开局生成对象，不改游戏安装目录；超武夹具将既有规则类型挂到测试发射建筑并缩短充电时间，不把测试改动用于比赛。

## 已运行

- .NET Release 构建与 `self-test` 通过：VR1 v5/v6 解析、Lua 单条／数组／请求、稀疏数组及重复对象弃权、YR 上限 1、进程协议 v1/v2、多文件／封装旧策略对照。复跑实战时使用复制到临时目录的 host，未停止其他任务的进程。
- 共享路径解锁后，标准 `target/release/ra-arena-vera.exe` 的 Release 构建通过。
- Rust host 单测 17/17、零售测试 24/24 通过，doc 测试目标通过（无 doctest）。
- `live-multi` 对 `idle`：12 步，每步 10 条，提交并接纳 120 条（`scatter`、`guard`、`stop` 各 40），对手等待 12 步。180 帧全部重放校验。用重建的 Release host 复跑，再以重建的 `fast` viewer 独立跟随生成的流，确认第 180 帧封口哈希同为 `d2b7c44a5f7e2143`。
- 越界到不可见地格的参数化移动得到 `invalid_action` 弃权，未生成完成回放。
- 上一轮原版 YR `contact` 通过：第 455/457 帧双方确认 P1 胜；没有一步超过一条（发送 26/25）。本轮以 .NET `self-test` 再查 YR 限额，未改变原生桥。
- 五个 Lua 夹具及提交版 `examples/iron-vs-brutal.json`（使用提交的单文件 `bots/iron.lua`，不使用工作区中的 Iron 变体）均复跑，七份回放也用重建的 Release host 再次校验，哈希未变：

| 夹具 | 结果 | 帧 / 已校验回放哈希数 | 哈希 |
| --- | --- | --- | --- |
| contact | contact 胜 | 647 / 648 | `f582aa9ff07d38d4` |
| tech | 超时，实际造出六类生产项 | 11500 / 11500 | `90967e4bfa25d6f9` |
| special | 超时，观察到油井改归属 | 5000 / 5000 | `008e15c52cc0ba8d` |
| transport | 探针检测效果后卖空，idle 胜 | 5581 / 5582 | `70648fd03a145b7e` |
| transport-modes | 探针检测效果后卖空，idle 胜 | 4577 / 4578 | `039475a56b9d2323` |
| 单文件 Iron 对内置 Hard（第 1 局） | 经证明的 Hard 胜 | 15439 / 15440 | `5805acaac4d1507a` |
| 单文件 Iron 对内置 Hard（第 2 局） | 超时 | 19000 / 19000 | `91eee1bc483c52a2` |

## 新动作与光标差异

下列 VERIFIED 指有零售引擎效果断言，不表示复刻鼠标像素拾取、键位优先级或多选行为。编排器验证本步公开能力，主机重查归属、视野及目标，后续失效由游戏事件处理。单测覆盖线格式、参数形状、空场景拒绝与批次去重；有零售实例的正向接纳和执行效果由实机夹具覆盖，不是全量合成单测。

效果夹具从 `View::offers` 和 `Checks::validate_with` 进入模拟帧，不启动 Lua 工作者。工厂夹具在生产完成后提交与主机自动出厂相同的 `PlaceProducedMobile`，跟踪实际出厂单位；整条进程协议及批次回放另由 `live-multi` 等对局覆盖。

| 动作 | 结果／效果 | 核心裁决与差异 |
| --- | --- | --- |
| `stop` | VERIFIED：清除远程移动的 NavCom | 本方可控移动对象，`Command::Stop`；保留原版 IDLE 的牵引、地形和任务例外，不强写任务枚举 |
| `scatter` | VERIFIED：步兵换格 | `local_techno_controllable_with`、未牵引，执行 `Scatter`；不允许建筑 |
| `guard`（本格／地格／对象） | VERIFIED：三种目标均写入警戒位置；敌方对象被拒 | 本方可控对象、可见地格，`Guard`；Arena 不公布盟友别名；不复刻 Ctrl+Alt 的完整按键分支 |
| `set_rally` / `primary_factory` | VERIFIED：第 489 帧造好灰熊，从选中工厂出厂，第 633 帧抵达集结格 | `local_takes_rally_point`、`factory_rally_cell_input_with`、`can_select_factory_primary`；两者要求本方；禁售中、禁止基地车回收，且请求及解析后的格都须可见 |
| `enter` | VERIFIED：ORCA 在 `AMRADR` 补满弹药 483 帧，维修厂补满 HP 237 帧，生化反应堆收纳 276 帧，坦克入碉堡 151 帧 | `entry_click_action_with` 为建筑和无线电接纳裁决；返航补弹用 `arena_aircraft_can_return`（真实 Dock 类型、空位和 CAN_LOAD），未穷举其他机型与停机坪，也不模拟飞机指针动作的其他分支 |
| `garrison` | VERIFIED：39 帧驻军 | `passenger::can_enter_transport` 的 Occupier 分支；非工程师／间谍，仅本方或可见中立驻军建筑 |
| `plant_c4` | VERIFIED：207 帧摧毁敌建筑 | C4/CanC4、铁幕状态、建筑类型和敌对关系；专用 Sabotage，不依赖普通攻击选武器；不开放友军强制爆破 |
| `sell_wall` | VERIFIED：可见本方围墙 overlay 移除，他方不获授权 | Overlay 与 WallOwner、可出售规则型；生效时再查所有者 |
| `move` / `attack_move` | VERIFIED：远格导航、对象移动 31 帧，对象攻击移动 65 帧造成损伤 | 地格 `arena_action_for` + `techno_can_attack_move`；对象 `object_move_click_with`／同一攻击查询；不模拟完整对象拾取或按键优先级，只用本席可见对象和可见格 |
| `deploy` | VERIFIED：Siege Chopper 切换、Chaos Drone 部署开火任务、奴隶矿车 317 帧变成炼矿厂 | `can_deploy_slash_unload`、放置查询、`unit_fires_on_deploy`；未穷举每种地图／地形与每个单位变体 |
| `unload`（碉堡） | VERIFIED：153 帧弹出乘员 | `EjectBunker` → 乘员 Deploy；必须仍有本方碉堡和本方乘员 |
| `detonate` | VERIFIED：34 帧真实植弹，手动引爆清除炸弹并损伤载体，敌席请求被拒 | `bomb_detonate_action` 和爆弹归属；stock 手动定时引爆关闭，临时图用 `CanDetonateTimeBomb=yes` 开启，没有改爆炸效果 |
| `recycle` | VERIFIED：315 帧粉碎并增加余额 | `entry_click_action_with` 的 Grind 判定、Eaten 任务；只对自有粉碎机 |
| `set_archive` | VERIFIED：默认不提供；规则开启后写入本方非工厂建筑的对象 ArchiveTarget | Arena 扩展，不宣称与 stock 界面等同 |
| `power_toggle` / 付费超武 | 默认关闭（分别要求 `allowPowerToggle` / `allowPaidSuperweapons`）；零售 stock 启动即使在测试地图加入相应键也不会按 Ares 形式读取规则，因此不能验证通电切换或付费结算 | 电力采用 Ares `TogglePowerAllowed`、`can_toggle_power` 和可选择／EMP／扭曲条件；付费复用 CanFire、目标规则、余额与两步票据。未增加 Ares 启动开关，也未把 stock 变种当作付费成功 |
| 计划模式 | 不提供 | 两端均不提供 |

## Stock 超武

| 项 | 零售效果 |
| --- | --- |
| 核弹 | VERIFIED：195 帧目标受爆炸伤害 |
| 天气控制 | VERIFIED：401 帧风暴进入 raging |
| 铁幕 | VERIFIED：151 帧目标坦克无敌 |
| 力场 | VERIFIED：151 帧本方建筑无敌；可见的敌方步兵格不是合法目标 |
| 心灵控制器 | VERIFIED：188 帧目标换主 |
| 基因突变 | VERIFIED：212 帧产生狂兽人 |
| 两种空降 | VERIFIED：两种均在 946 帧观察到新生成的步兵落地，不把机内暂存乘员当作交付 |
| 侦察机 | VERIFIED：151 帧产生 `SPYP` |
| 心灵探测 | VERIFIED：151 帧原黑幕地格被揭示 |
| 超时空 | VERIFIED：151 帧确认源；选源后不能再次选源，未确认时不能选目的；152 帧接受目的格并清除选源状态，坦克落在被建筑占用的目的格旁 |
| 无目标请求（非默认 stock） | VERIFIED：测试地图给天气控制设置 `Action=None`，拒绝即使可见的显式地格；无目标记录启动风暴，401 帧进入 raging |

超武使用 `superweapon_views_for_owner` 的就绪、供电和余额字段及 `super_weapon_target_check`；该目标查询在 stock 不额外限制铁幕的点选对象。力场复用界面的 `force_shield_accepts_object`，但按堆叠格的建筑投影，不复刻画面遮挡下的拾取优先级。超时空额外约束源、目标可见且 3×3 不跨可玩边界，比鼠标更严格。所有目标型禁止黑幕／迷雾／地图外；无目标类型只接受无目标请求（主机格式为 `0 0 0`）。

剩余边界：没有逐项图形光标对照，也未穷举同类单位、建筑和地图地形。原版规则会话无法证明 Ares 正向效果；Ares 断电、付费扣款及双步票据仍需在真正加载 Ares 的会话验证。

## 复验方式

先用 `RA2_DIR` 或 `RA_ARENA_GAME_DIR` 指定自备零售目录，再从仓库根运行：

```text
cargo test --release --locked -p ra-arena-vera --lib
cargo test --release --locked -p ra-arena-vera --test retail -- --ignored --nocapture --test-threads=1
dotnet run --project dotnet/Arena -c Release -- self-test
```

Windows 若有对局占用标准 host，另设 `CARGO_TARGET_DIR` 后构建并用 `--vera-host` 指向该目录；不要关闭其他对局。零售夹具只在临时地图或自身模拟中创建规则和单位，不把这些调整用于实战回归。
