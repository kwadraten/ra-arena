# C++ bot 提交与构建规范

C++ 提交是**源码赛制**：选手在 `bots/<提交名>/` 交付 C++20 源码与元数据，主办方用统一构建 CLI 编译为预构建 staging 目录，比赛只加载构建产物。**Windows x64 + VERA 是正式复测平台**，正式计分必须显式加 `--ranked-cpp`；除此之外的所有 C++ 对局（Windows 自测、Linux `--allow-unsandboxed-cpp` 本机跑）一律不排名。运行时协议为 [Bot 进程协议](bot-protocol.md) v2。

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

- **允许**：完整的 C++20 标准库；提交目录内的本地头文件；以 `constexpr` 常量数组等形式内嵌进源码的权重与参数（例如小型 MLP 权重直接写成头文件中的 `constexpr` 表）。
- **不允许**：任何二进制文件（`.exe`/`.dll`/`.lib`/`.obj`/`.bin` 及二进制权重、数据文件）、训练或数据处理脚本、构建脚本（`CMakeLists.txt`、`*.vcxproj`、Makefile、构建批处理等）。评测平台不接受选手自备的构建系统，也不随编译运行选手脚本。
- 不要把日志、会话、回放、凭据或账号信息放进 bot 目录。

## 2. 统一构建 CLI

```powershell
python tools/build-cpp-bot.py --bot bots/<提交名> --out <新目录> [--compiler PATH_OR_NAME]
```

- `--bot` 为源码提交目录；`--out` 必须是**尚不存在**的新目录；`--compiler` 覆盖编译器（绝对路径或 PATH 名），Windows 默认 `cl`（需要已激活含 INCLUDE/LIB 的 MSVC 环境），Linux 默认先试 `g++` 再试 `clang++`；`--self-test` 编译并运行内置探针验证工具链。
- Windows 构建固定为 MSVC `cl`、目标 `win-x64`、固定选项 `/nologo /std:c++20 /O2 /MT /EHsc /utf-8 /Zc:__cplusplus`；`/MT` 静态链接 CRT，产物不依赖 VC++ 可再发行包。Linux 构建用 `g++`/`clang++ -std=c++20 -O2` 产 `linux-x64` 回执与 `bot` ELF，仅供可信本机自测。
- Windows 正式构建统一使用 `/STACK:8388608`，主线程栈预留为 8 MiB。PE 声明的主线程栈预留或初始提交量超过 8 MiB 即不合格，裁判和 Elo 均拒绝加载。每席仍受进程内存上限约束。
- 构建在输出树内的字节级快照里进行：参数列表不经 shell、flags 固定、每次调用有超时、环境白名单剔除 `CL`/`_CL_`/`LINK`/`CFLAGS` 等注入变量。**构建脚本本身不做沙箱**；正式 Windows 构建由主办方指定的外部环境完成，裁判机只接收暂存成品。Linux 产物由 RunPod 实例构建，单独流转，不参与 Windows 排名。见 [部署文档](cpp-windows-deployment.md)。
- 产出的 staging 目录（快照编译完成后即删除，不留 `.obj`/中间文件）：

```
<out>/
  bot.json      与输入字节一致的元数据副本
  build.json    构建回执 {"schemaVersion":1,"target":"win-x64","sourceSha256":"…","binarySha256":"…","toolchain":"…"}
  bot.exe       win-x64 PE 映像（linux-x64 目标为 bot ELF）
```

- `build.json` 是 **staging 记录而不是来源证明**：`sourceSha256` 回指源码快照，`binarySha256` 必须与 `bot.exe` 的实际 SHA-256 一致；`toolchain` 形如 `msvc-19.44`。
- 加载校验要求：staging 是普通目录（各级无符号链接/目录联接点），成员是普通文件；`bot.exe` ≤128 MiB 且为合法 `win-x64` PE（或 `linux-x64` ELF）映像。staging 产物放在 `runtime/` 一类的本地产物目录，不提交进 Git。

## 3. 比赛配置与门控

```json
{
  "bots": {
    "mybot": { "kind": "cpp", "path": "../../runtime/cpp-bots/mybot" }
  }
}
```

- `kind: "cpp"` 的 `path` 指向**预构建 staging 目录**（不是 `.exe` 路径，也不是源码目录）；相对路径以配置文件目录为基准。可附 `sha256` 钉住二进制（64 位十六进制）。`entry`、`args`、`trustedBots`、`--allow-exe-bots` 都与 `cpp` 无关——`cpp` 席位不需要也不接受信任旁路，正式桌不得设 `trustedBots`、不得含 `kind: "exe"` 席位。
- **排名门控**：含 `cpp` 席位的对局默认 `manifest.cppMode: "development"`、不计排名（`ranked: false`）。计入验收的对局必须显式加 `--ranked-cpp`，它要求全部条件同时成立：Windows x64、由同一固定版本 MSVC 构建的 `win-x64` staging、VERA 后端（`--engine vera`）、`--mode headless --timing lockstep`、CPU 限额生效、**`--trace none`**、全部外部参赛席为 staged `cpp`（允许 `native-easy`/`native-medium`/`native-brutal` 引擎内置 AI 席），且没有 `trustedBots`/`--allow-exe-bots`/未沙箱旁路；违反任一条件直接拒绝运行。
- **平台门控**：Windows 上 `cpp` 席位经每席 AppContainer+Job 启动（验收门槛见 [部署文档](cpp-windows-deployment.md)）；Linux 上必须显式加 `--allow-unsandboxed-cpp`——Linux 专用、无沙箱、可信本机功能自测、永不排名，不在提交机器上运行陌生人的二进制；其他平台没有 C++ runner。
- **trace 与诊断**：公开 `cpp` 席位支持本席 [trace](trace.md)（`trace: "own"` + `--trace-bot <名>`），`act.log` 记入步日志、stderr 丢弃、错误只报类别、源码不复制进比赛输出；`hidden` 保留给调试限制，正式桌不开。

## 4. 运行时协议（v2）

- 每席每场启动一个新进程，stdin 收到 `BOOT\n` 后完成初始化，回复 `{"type":"ready","protocolVersion":2}`（`cpp` 必须是 `2`，可带 `name`/`version`）；随后逐行接收 `BotView` 并回复一行 `act`。
- C++ 提交使用**公开 v2**：`actionIds` 数组回复、`r:` 参数化请求、可选 `act.log` 字符串数组（计入 16 KiB 回复上限，选中的公开席位记入 trace），观测字段全集即 [bot-protocol.md](bot-protocol.md#观测-botview) 的 v2 表。C++ 只跑 VERA 后端：`maxOrdersPerStep` 与协商后的可选字段（`economy?`、对象 `cargo?`/`occupants?`/`capacity?`、地形 `gems?`/`object?`/`overlay?`、`players?`、`superweapons?`、`allies?`、`exploredTerrain?`、`superweaponTimers?`）按 host 能力出现，bot 必须忽略不认识的字段。
- 计时与资源同其他外部 bot：10 秒启动预算、`botMs` CPU 裁定、锁步软/硬墙钟、默认 256 MiB `workerMemoryMb`；程序只能依赖 stdin/stdout 协议，不要依赖读取 bot 目录外的文件、网络、注册表或创建子进程。
- 参考起点：最小骨架 [examples/ladder/minimal-cpp-bot/](../examples/ladder/minimal-cpp-bot/)与 [examples/cpp-sdk/](../examples/cpp-sdk/) 的 `ra_arena_bot.hpp`（协议主循环与 `Value` 访问器，构建时自动加入 include 路径）。

## 5. 自测与验收

- 1v1 自测模板用 `kind: "cpp"` 的 `contestant` 席指向暂存目录，对手为四支暂存 C++ 陪练（`themelios`、`stardust`、`iron`、`turtle`，不使用内置 AI）。模板使用 Windows 沙箱并保持 `trustedBots` 关闭；本地开发调试也可自行使用内置 AI 对练。[冰天雪地](../examples/ladder/sparring-cpp-1v1-ice.json) · [万福玛利亚](../examples/ladder/sparring-cpp-1v1-hail-mary.json) · [埃及之旅](../examples/ladder/sparring-cpp-1v1-egypt.json) · [沙丘一角](../examples/ladder/sparring-cpp-1v1-dune.json) · [复现指南](sparring-deployment.md)

```powershell
dotnet run --project dotnet/Arena -c Release -- run --engine vera --mode headless --timing lockstep `
  --config examples/ladder/sparring-cpp-1v1-ice.json --out runs/<新目录>
```

- 该命令在 Windows 上跑通即本席 trace 自测（模板已置 `trace: "own"`、`traceBot: "contestant"`），可用 `trace summary`/`show` 检查决策与 `log`；一切未加 `--ranked-cpp` 的运行都不计排名。
- Linux 可信本机自测加 `--allow-unsandboxed-cpp`（永不排名）。
- 机器学习不是参赛要求；[模型验收规范](cpp-model-evaluation.md)只适用主办方自研模型。
