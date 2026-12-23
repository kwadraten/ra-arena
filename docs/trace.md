# Bot Trace：看候选、复跑决策、定位回放

VERA 的 trace 只记录每轮至多一个公开的 C++ 或 WASM 席位。默认 `own`，不指定名称取 P1；换边时建议 `--trace-bot contestant` 跟随所选 bot。没有该 bot，或该席是隐藏 bot、可信 `exe` 或引擎内置 AI 时，该轮不记，不回退到另一席。`--trace own|compact|none` 覆盖配置；正式排名必须 `--trace none`。CnCNet 本机兼容后端不产生逐步 trace。

**不记录对手视角、回复或日志。** 观测仍含本席本来就能看见的敌人；`players` 与 `owner` 若提供，也与 bot 收到的内容相同。开发者可在赛后分析自己获准查看的自测产物。正式比赛的回放和运行目录可能包含非公开信息，不能通过 trace 设置限制访问。

## 轻量格式 v2

`--trace compact` 沿用实战的编码协商。每个实际下发步保留步号、帧、编码、字节数、SHA-256、当步公开的 matchInfo 更新、经济与对象数量、回复、日志、用时和回执。`counts` 的顺序为己方单位、建筑、敌方接触、地形格和候选数。封口时另记实际下发步数 `sentSteps`。摘要覆盖分片前载荷，包括 JSON 结尾的换行。未发送的决策没有观测记录。结尾绑定同轮 `engine/round-N.json` 和 `replays/round-N.json` 的 SHA-256。没有完整结尾时仍可读取已有摘要。

`summary`、普通 `show`、`query --chosen`、`query --rejected` 和 `frame` 直接读日志。`show --full`、`query --offered`、`export` 与 `rerun` 需要匹配的 VERA 主机及游戏资源，可设置 `RA_ARENA_VERA_HOST` 和 `RA_ARENA_GAME_DIR`。从开局依次恢复席位视野、地形差量和别名，按发送时的编码逐步比对长度与摘要。缺少原件或校验失败会报错。

```powershell
RaArena trace export $trace --from 10 --to 80 --out observations.jsonl
```

导出步号包含两端，只写实际发送的观测。目标文件必须不存在。整局校验成功才发布。要保留脱离引擎的复跑能力，请选 `own`。

## 文件格式 v1

输出目录中 `trace/round-N/p1-contestant.jsonl`（座次变更时可为 `p2-…` 等）是未压缩的 UTF-8 JSON Lines，长局注意空间。`manifest.json` 记录有效 `trace` 和 `traceBot`，`results.jsonl` 的 `traceFiles` 列出相对路径。磁盘写入错误不判 bot 弃权；异常停止可能没有结尾。

1. `type: "header"`：轮次、席位、引擎、地图、种子、指纹、协议版本、`botWorker`、计时与内存设置及回放相对路径。启动失败时部分字段可能缺失。
2. `type: "step"`：`step` 对应 `observation.tick`（从 0 开始，实时模式可能跳号），`frame` 是本席引擎帧。`observation` 嵌入实际发出的 JSON 字节，仅省末尾 LF；`reply` 为单条、数组或 `null`；`outcomes` 含动作 `id`、能从本席解析的 `kind`/`type`、`status`、可选 `reason`。`wallMs`、`cpuMs` 是裁判测量，另可能有 `startupMs`、`timingEvent`、`cpuCycles` 或 `fault`。`late` 表示逾期，`incomplete` 表示未拿到最后回复。没有发观测的忙步不写行。
3. `type: "result"`：局状态、赢家、本席结果、最后可用帧及裁判决策轮数。不复制对手观测或引擎内部诊断。

`admitted` 表示 VERA 入队或收录回放，不保证移动、伤害等效果；`rejected` 为校验拒绝，`invalidated` 为未入队、逾期或本轮先结束，`unknown` 为没有回执。原因只给通用类别，不给内部编号或隐藏状态。

调试日志写入 v2 `act.log` 字符串数组，计入 16 KiB 回复上限；仅选中的公开 C++ 席记录。stdout 必须只写协议行，stderr 丢弃。日志构造和传输仍有开销。

## CLI

从项目根目录完成[公开 C++ 模板的 staging 与 VERA 构建](../README.md#运行-vera)后执行。遭遇战没打赢可返回 2，仍可检查已写出的 trace。

```powershell
$arena = '.\dotnet\Arena\bin\Release\net8.0\RaArena.exe'
& $arena run --config examples/cpp-vs-brutal.json --round 1 --out runs/debug --trace own --trace-bot contestant
$trace = 'runs/debug/trace/round-1/p1-contestant.jsonl'
& $arena trace summary runs/debug
& $arena trace summary $trace --json
& $arena trace show $trace --step 20 --context 2
& $arena trace query $trace --kind produce --offered
& $arena trace query $trace --kind produce --chosen --from 10 --to 80
& $arena trace rerun $trace --bot runtime/cpp-bots/contestant --diff
& $arena trace frame $trace --step 20
```

- **summary**：按轮次或文件汇总资金、电力、动作接收及拒绝、时延和日志；`--json` 返回结构化数组。
- **show**：查看步数、观测摘要、回复、回执与日志；`--full` 显示完整观测，`--context K` 查看附近步。
- **query**：`--offered`（默认）查本步候选，`--chosen` 查回复，`--rejected` 查被拒绝或失效的指令；`--kind`、`--type` 区分大小写。
- **rerun**：`--bot` 接受 staging 目录、内联 bot 配置对象或独立 JSON 配置文件（其中的相对路径按文件目录解析）。Linux C++ 默认走每席 cgroups 轻量隔离（无 cgroups v2 写权限的受限 Linux 本机可信自测可加 `--allow-unsandboxed-cpp`）；Windows 本地开发仍经 AppContainer+Job；可信 `exe` 必须显式标成 `kind: "exe"` 并加 `--allow-exe-bots`。Wasm 复跑沿用既有 Windows 隔离。原轨迹启用 CPU 计时时使用裁判托管的操作数上限，关闭 CPU 计时时使用独立测试上限。按原始观测、协议版本和预算比较有序指令或故障类别，`--diff` 输出差异。0 一致、2 有差异、1 未完成或出错。**开环复跑**使用原有观测，v2 按原回放重建，后续观测不随新指令变化，不能据此验证战果。
- **frame**：需要同目录树下封口的 VERA 回放，输出定位本席帧的 [viewer 控制命令](vera-viewer.md#脚本控制与离屏渲染p2b)。观测帧 `F` 对应 `seek F`，是决策前画面；不要加上下单后的模拟步。
