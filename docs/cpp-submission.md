# C++ bot 提交与构建规范

C++ 提交是**源码赛制**：选手在 `bots/<提交名>/` 交付 C++20 源码与元数据，主办方用统一构建 CLI 编译为预构建 staging 目录，比赛只加载构建产物。**Linux x64 + VERA（cgroups 轻量隔离）是标准正式复测平台**，正式计分必须显式加 `--ranked-cpp`；除此之外的所有 C++ 对局（开发自测、无沙箱本机跑、Windows 本地兼容跑）一律不排名。运行时协议为 [Bot 进程协议](bot-protocol.md) v2。

## 1. 提交目录

```
bots/<提交名>/
  bot.json          必填，C++ 元数据
  main.cpp          至少一个 .cpp，全部列入 sources
  lib/util.h        本地头文件不必列入 sources
  lib/util.cpp
  README.md / self-test-summary.md（可选，仅这两个文档文件名）
```

构建工具扫描整个提交目录，白名单之外一律拒绝：只允许 `.cpp`、`.h`、`.hpp`、`.hh`、`.hxx`、`.inl` 与顶层的 `bot.json`、`README.md`、`self-test-summary.md`。全目录都是无 BOM 的 UTF-8 纯文本（任一文件含 NUL 字节即判二进制拒绝）；单文件 ≤512 KiB，合计 ≤8 MiB，文件总数 ≤256，各级目录与普通文件、无符号链接/联接点，不出现隐藏名（`.` 开头）。路径用 `/` 分隔、纯 ASCII、总长 ≤240 字节、不以 `-` 开头、无 `.`/`..`/空段；目录名与文件主干（不含扩展名）为 `[A-Za-z0-9_-]+`。

### bot.json（必填）

```json
{
  "language": "cpp",
  "name": "my-cpp-bot",
  "version": "1.0.0",
  "sides": [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
  "sources": ["main.cpp", "lib/util.cpp"]
}
```

| 字段 | 说明 |
| --- | --- |
| `language` | 必填，必须为 `"cpp"` |
| `sides` | 必填，1–10 个互不重复的 0–9 国家编号；未显式指定席位 `side` 时按席位轮换（国家表见 [C++ Bot 手册](bot-api.md#国家编号)） |
| `sources` | 必填，1–256 个互不重复（不区分大小写比较）的 `.cpp` 相对路径 |
| `name` | 可选，`[A-Za-z0-9_-]{1,32}`；缺省用配置名 |
| `version` | 可选，≤64 个 UTF-16 代码单元的无控制字符字符串 |

`bot.json` ≤32 KiB，只接受上表五个字段——任何额外字段都拒收（构建脚本选项不被接受），字段不得重复。`sources` 中列出的每个 `.cpp` 必须存在；只有列出的翻译单元参与编译，被 `#include` 的本地头文件自动随编译收集、不重复列出。

### 允许与不允许的内容

- **允许**：完整的 C++20 标准库；提交目录内的本地头文件；以 `constexpr` 常量数组等形式内嵌进源码的权重与参数。
- **不允许**：任何二进制文件（`.exe`/`.dll`/`.lib`/`.obj`/`.bin` 及二进制权重、数据文件）、训练或数据处理脚本、构建脚本（`CMakeLists.txt`、`*.vcxproj`、Makefile、构建批处理等）。评测平台不接受选手自备的构建系统，也不随编译运行选手脚本。
- 不要把日志、会话、回放、凭据或账号信息放进 bot 目录。

## 2. 统一构建 CLI

```bash
python3 tools/build-cpp-bot.py --bot bots/<提交名> --out <新目录> [--compiler PATH_OR_NAME]
```

- `--bot` 为源码提交目录；`--out` 必须是**尚不存在**的新目录；`--compiler` 覆盖编译器（绝对路径或 PATH 名），Linux 默认先试 `g++` 再试 `clang++`，Windows 本地开发默认 `cl`（需要已激活含 INCLUDE/LIB 的 MSVC 环境）；`--self-test` 编译并运行内置探针验证工具链。
- Linux 正式构建使用 `g++` / `clang++`（`-std=c++20 -O2`），产出目标为 `linux-x64` 的回执与 `bot` ELF 可执行文件。Windows 本地开发或历史兼容构建固定为 MSVC `cl`、目标 `win-x64`、固定选项 `/nologo /std:c++20 /O2 /MT /EHsc /utf-8 /Zc:__cplusplus`（静态链接 CRT，并统一以 `/STACK:8388608` 限制主线程栈预留与初始提交量 ≤ 8 MiB）。
- 构建在输出树内的字节级快照里进行：参数列表不经 shell、flags 固定、每次调用有超时、环境白名单剔除 `CL`/`_CL_`/`LINK`/`CFLAGS`/`CXXFLAGS` 等注入变量。**构建脚本本身不做沙箱**；正式 Linux 构建由主办方指定的独立构建环境完成，裁判机只接收 `linux-x64` 暂存成品。见 [Linux 部署文档](cpp-linux-deployment.md)。
- 产出的 staging 目录（快照编译完成后即删除，不留 `.obj`/`.o` 等中间文件）：

```
<out>/
  bot.json      与输入字节一致的元数据副本
  build.json    构建回执 {"schemaVersion":1,"target":"linux-x64","sourceSha256":"…","binarySha256":"…","toolchain":"…","sdkSha256":"…","definitionSha256":"…"}
  bot           linux-x64 ELF 映像（win-x64 本地开发目标为 bot.exe PE）
```

- `build.json` 是构建记录，不能证明来源。`sourceSha256` 回指源码快照，`binarySha256` 必须与 `bot`（Windows 下为 `bot.exe`）的实际 SHA-256 一致。`toolchain` 形如 `g++-13`、`clang++-18`（Windows 下形如 `msvc-19.44`）。
- `sdkSha256` 记录构建工具提供给编译器的 `ra_arena_bot.hpp` 快照摘要，`definitionSha256` 记录同批 `arena.toml` 的摘要。两者均按文件原始字节计算 SHA-256，不能证明选手代码实际调用了哪些接口。旧版回执可同时省略这两个字段。
- 加载校验要求：staging 是普通目录（各级无符号链接/目录联接点），成员是普通文件；`bot`（或 `bot.exe`）≤128 MiB 且为合法 `linux-x64` ELF（或 `win-x64` PE）映像。staging 产物放在 `runtime/` 一类的本地产物目录，不提交进 Git。

## 3. 比赛配置与门控

```json
{
  "bots": {
    "mybot": { "kind": "cpp", "path": "../../runtime/cpp-bots/mybot" }
  }
}
```

- `kind: "cpp"` 的 `path` 指向**预构建 staging 目录**（不是 `.exe` 路径，也不是源码目录）；相对路径以配置文件目录为基准。可附 `sha256` 钉住二进制（64 位十六进制）。`entry`、`args`、`trustedBots`、`--allow-exe-bots` 都与 `cpp` 无关——`cpp` 席位不需要也不接受信任旁路，正式桌不得设 `trustedBots`、不得含 `kind: "exe"` 席位。
- **排名门控**：含 `cpp` 席位的对局默认 `manifest.cppMode: "development"`、不计排名（`ranked: false`）。计入验收的对局必须显式加 `--ranked-cpp`，它要求全部条件同时成立：Linux x64（cgroups 轻量隔离）、由同一固定版本 Linux C++20 工具链构建的 `linux-x64` staging、VERA 后端（`--engine vera`）、`--mode headless --timing lockstep`、CPU 限额生效、**`--trace none`**、全部外部参赛席为 staged `cpp`（允许 `native-easy`/`native-medium`/`native-brutal` 引擎内置 AI 席），且没有 `trustedBots`/`--allow-exe-bots`/未沙箱旁路；违反任一条件直接拒绝运行。
- **平台门控**：Linux x64 上 `cpp` 席位默认经每席 cgroups 轻量隔离（`cpp-cgroup`）启动（验收门槛见 [Linux 部署文档](cpp-linux-deployment.md)）；在无 cgroups v2 写权限的受限 Linux 开发环境，可显式加 `--allow-unsandboxed-cpp` 做可信本机功能自测（无沙箱、永不排名，不在提交机器上运行陌生人的二进制）。Windows 保留 AppContainer+Job 供本地开发或历史复核（见 [Windows 部署文档（历史）](cpp-windows-deployment.md)）；其他平台没有 C++ runner。
- **trace 与诊断**：公开 `cpp` 席位支持本席 [trace](trace.md)（`trace: "own"` + `--trace-bot <名>`），`act.log` 记入步日志、stderr 丢弃、错误只报类别、源码不复制进比赛输出；`hidden` 保留给调试限制，正式桌不开。

## 4. 运行时协议（v2）

- 每席每场启动一个新进程，stdin 收到 `BOOT\n` 后完成初始化，回复 `{"type":"ready","protocolVersion":2}`（`cpp` 必须是 `2`，可带 `name`/`version`）；随后逐行接收 `BotView` 并回复一行 `act`。
- C++ 提交使用[公开 v2 定义](../examples/cpp-sdk/arena.toml)。按 [SDK 说明](../examples/cpp-sdk/README.md) 处理本席观测，忽略未知观测字段，按本步上限和能力下令。
- 计时与资源同其他外部 bot：10 秒启动预算、正式赛每席每步 800 ms CPU、每席整局 30 秒超额储备、单步 CPU 上限 4000 ms、锁步软/硬墙钟、每席固定 256 MiB `workerMemoryMb`。程序只能依赖 stdin/stdout 协议，不要依赖读取 bot 目录外的文件、网络、注册表或创建子进程。
- 参考起点：最小骨架 [examples/ladder/minimal-cpp-bot/](../examples/ladder/minimal-cpp-bot/)与 [examples/cpp-sdk/](../examples/cpp-sdk/) 的 `ra_arena_bot.hpp`（协议主循环与 `Value` 访问器，构建时自动加入 include 路径）。

## 5. 自测与验收

- 1v1 陪练基准使用 VERA20K 0.5.4 内置 medium AI（`native-medium`）、brutal AI（`native-brutal`）、Vera AI（`native-vera` 或以 `nativeAiDifficulty: "vera"` 启动），以及主办方提供的 Buro、NexGen、Vanguard 陪练。注意经济差异：Vera AI 的开局资金、采矿收入和出售退款与玩家相同，medium 和 brutal 保留难度加成，Buro、NexGen、Vanguard 没有经济加成。自测配置可参考 [遭遇战](../examples/cpp-vs-brutal.json)、[Vera AI 单挑](../examples/cpp-vs-vera.json)（含本席 trace）与 [Vera AI 一对多](../examples/cpp-vs-vera-team.json)；Buro 配置与说明见 [Buro 陪练](../sparring/rust/buro/README.md)，NexGen 配置与说明见 [NexGen 陪练](../sparring/rust/nexgen/README.md)，Vanguard 配置与说明见 [Vanguard 陪练](../sparring/rust/vanguard/README.md)。内置 AI、Buro、NexGen、Vanguard 均只用于非排名自测。

```bash
dotnet run --project dotnet/Arena -c Release -- run --engine vera --mode headless --timing lockstep \
  --config examples/cpp-vs-vera.json --out runs/<新目录>
```

- 该命令跑通即本席 trace 自测（示例已置 `trace: "own"`、`traceBot: "contestant"`），可用 `trace summary`/`show` 检查决策与 `log`；一切未加 `--ranked-cpp` 的运行都不计排名。
- 无 cgroups v2 写权限的受限 Linux 环境（如无特权容器）本机可信自测可加 `--allow-unsandboxed-cpp`（永不排名）。
- 选手可自行决定是否使用机器学习。采用模型的选手与其他外部席位遵循相同的[计时规则](bot-protocol.md#计时限制和弃权)。
