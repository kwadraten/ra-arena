# P6 暂缓全面迁移到 Rust

继续使用 Rust VERA host、.NET 8 编排和独立 Lua Native AOT worker。当前批量评测主要消耗在 VERA。每帧决策、观测大的负载适合优先优化宿主间的数据表示。P6 保留 Lua-CSharp 0.5.8，也保留进程隔离与现有 bot SDK 的可复现性。 [P6 性能报告](perf-report.md#p6-全链路性能剖析)

## 已测成本与迁移上限

下表使用优化后单局。编排与 worker 墙钟按 `NativeView` 解析、决策整段及向 host 回传求和，包含 Lua、trace 和 worker stdio 的调度。数据路径再扣除实际 Lua `decide` 与可关闭的 trace 写入，包含仍需在 Rust 保留的投影、动作校验和建表。进程 CPU 来自协调器加 AOT worker 的采样，占整棵对局进程树 CPU 时间的比例。host 与协调器的 VR1 往返余量单列，它同时含两端工作。

| 负载 | 编排与 worker 墙秒（占整局） | 其中数据路径秒（占整局） | 编排与 worker CPU 占比 | VR1 往返余量秒 |
| --- | ---: | ---: | ---: | ---: |
| Dune／16 | 2.99（11.3%） | 2.29（8.6%） | 5.7% | 0.28 |
| ice／16 | 0.64（2.9%） | 0.48（2.2%） | 4.2% | 0.12 |
| Dune／1 | 23.55（39.7%） | 18.90（31.9%） | 26.9% | 2.01 |
| ice／1 | 8.24（16.3%） | 6.01（11.9%） | 12.1% | 1.54 |
| 10 分钟 `plot`／16 | 13.16（22.9%） | 11.97（20.8%） | — | 0.76 |

Dune 默认间隔即使把数据路径和 VR1 往返余量全部消除，单局墙钟估算上限也只有约 **1.11×**。ice 默认约 **1.03×**。Dune／1 的对应上限约 **1.55×**，表明每帧模式对协议优化更敏感。Rust 版本仍需生成本席安全观测、构造 Lua 值和验证回复，实际收益应低于这个简化估算。若重做 VR1 视图生成，另需测量其原生候选枚举和 TSV 编码各自的成本。AOT worker 的 ready 握手为 58–82 ms／局，绝对开销主要影响很短的对局。Dune 默认间隔 `--trace none` 的批量测试中，默认线程池下协调器与 worker 共占 **4.8–5.9%** 的对局 CPU。并发 8 的 Rayon 线程数调到每 host 2 个后，吞吐 **262.8 → 521.1 局／小时**。此时 .NET 两进程合计占 13.1%，其绝对 CPU 时间基本持平，当前主要收益来自模拟线程调度。

| 迁移收益 | 边界 |
| --- | --- |
| 延迟／吞吐 | 进程内 `mlua` 可从过滤后的 Rust 结构直接投影 Lua，省去 VR1 编码、双段 stdio、JSON 编解码和出入进程调度。低频对局的模拟耗时基本保留。必须分开量测 VERA 路径、协议移除和 Lua 解释器替换。 |
| 内存 | Dune 批量 N=1 的协调器、AOT worker 各自采样峰值约 60／23 MiB RSS。融合可省进程常驻开销和中间副本，仍需分配 VM、脚本状态和 `BotView`。峰值相加仅表示量级。 |
| 部署 | VERA 评测可把编排和 host 做成一个可执行文件。把同一个可执行文件作为子进程运行 Lua，部署也可共用一个文件，同时保留子进程故障遏制。零售资源、观战器和封装陪练仍各自分发。 |
| 跨平台 | Rust host 已可跨平台构建，.NET 8 和 Native AOT 也有 Linux 构建路径。移除 .NET 运行时可简化 VERA 打包。Windows CnCNet 仍依赖 YR、Syringe、Spawner 和原生桥。 |

## 重写面与验证

- **代码量。** P6 前后的 C# 对照面约 7,900 行。编排／VERA 后端约 1,200 行，视图／协议／Lua worker 约 2,500 行，封装及载入约 450 行，trace／视频约 1,170 行，测试约 1,300 行，兼容后端另有约 1,280 行。它们已固化配置和历史格式、双席轮换、选手故障、帧与回执处理、计时、进程生命周期及保密边界。留 .NET 兼容后端须维持实现间的 SDK、评分及格式契约。全迁还须重写 `WindowsRuntime` 的桌面、Job 和进程启动，以及 `Assets` 的零售 staging、`spawn.ini`、配置和地图转换，并复测原版 YR。
- **Lua 语义。** 现有 worker 使用 Lua-CSharp 的 Lua 5.2 接口。PUC Lua 5.2 是较近的比对起点。5.4 默认 integer／float 分型、整数回绕、`//`、位操作和标准库差异都会改变旧脚本的算术及字符串结果。LuaJIT 以 5.1 为基础，带 BitOp 和 FFI，需核对 5.2 API 和数字边界。Luau 同样基于 5.1，有自己的库集合、双精度 `number`、限制和中断机制。对每个候选都要覆盖字节与 UTF-8 字符串、模式匹配、`string.format`、边界整数、`bit32`、`math.random`、遍历次序、协程及错误文字。公开错误可被 `pcall` 观察，外部故障类别须继续稳定。 [Lua 5.2 手册](https://www.lua.org/manual/5.2/manual.html) · [Lua 5.4 手册](https://www.lua.org/manual/5.4/manual.html) · [LuaJIT 扩展](https://luajit.org/extensions.html) · [Luau 兼容性](https://luau.org/compatibility/)
- **沙箱与预算。** 用显式库白名单及只读 `api` 代理，保留 payload-only `require`，禁用 IO、OS、debug、动态载入、原生模块和 LuaJIT FFI。每席使用独立 VM。`mlua` 的 PUC/LuaJIT 路径有计数 hook，Luau 有 sandbox 和安全点中断。需要覆盖新协程、不可吞掉的预算违规状态、调用深度、整局预算、VM 内存上限、原生库长调用和独立硬墙钟。VM 计数器无法硬中止卡住的原生调用。进程内错误、OOM、崩溃或阻塞会扩大到整个 host，故障注入通过以前，公开不受信任 bot 保持子进程边界。 [mlua Lua API](https://docs.rs/mlua/latest/mlua/struct.Lua.html) · [Luau 沙箱文档](https://luau.org/sandbox/)
- **封装和迁移测试。** 当前 Native AOT sealed bot 通过进程协议收发原有 JSON，可先保留为兼容选手，再考虑移植压缩／加密 stub、内存载入及错误脱敏。原有封装内无明文落盘，持有产物仍可取得其中的密钥。迁移门槛包括进程协议 v1/v2、普通/目录/隐藏/sealed、可执行陪练、CPU/墙钟故障、敌我隔离、受限 action token、旧 trace rerun 和两引擎实机测试。比对同一批 trace 的逐步观测、指令和回执后，再用闭环终局和逐帧哈希确认等价。 [封装部署](sparring-deployment.md) · [进程协议](bot-protocol.md) · [Trace 格式](trace.md)

## 重开条件

用默认间隔、`--trace none`、并发 4 和 8，在至少两张地图及有大观测的代表 bot 上复测。若可删除的数据路径稳定超过整局 **25%**，或保留进程隔离的原型在同等资源及预算下将 **matches/hour 提高至少 20%**，再推进 VERA 迁移评估。最小原型应只替换内部数据传递和单一公开 Lua runner，先用已记录的 trace 验证动作和错误等价，再加闭环回放、资源边界及平台测试。当前默认负载离门槛较远，P6 不实现 `mlua` 原型。
