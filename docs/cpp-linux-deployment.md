# C++ bot Linux 部署与复测规范

C++ bot 是原生程序，握手前就能运行；协议计时本身不构成沙箱。**Linux x64 裁判机**通过**每席 cgroups 轻量隔离**与低权限环境运行对局，是当前标准的正式评测与排名口径。正式裁判机不编译选手代码，仅接收已校验的 `linux-x64` 暂存产物。选手提交要求见 [C++ 提交规范](cpp-submission.md)；第一赛季曾使用的 Windows x64（AppContainer+Job）方案归档于 [Windows 部署规范（历史）](cpp-windows-deployment.md)。

## 1. 环境分工

| 环境 | 用途 |
| --- | --- |
| 独立 Linux x64 构建环境 | 由主办方指定；用固定版本 `g++` / `clang++` 和 `tools/build-cpp-bot.py` 生成 `linux-x64` 暂存产物 |
| Linux x64 正式裁判机 | 仅导入 `linux-x64` 暂存产物；以专用低权限非 root 账号、每席独立 cgroups 轻量隔离运行 VERA 无头锁步，是标准排名口径 |
| 本地开发环境（Linux / Windows） | 用于功能自测、回放调试与观战；不计排名。未带 `--ranked-cpp` 的运行在 manifest 中记为 `cppMode: "development"` |

Linux 与 Windows 产物不可互换；正式复测统一使用同一固定工具链产出的 `linux-x64` ELF 暂存产物。

## 2. 外部构建与产物交接

- 只从主办方认可的构建来源接收产物。外部构建环境负责隔离编译及记录源码快照；评分机不接收选手源码或构建脚本，不共享构建账号和凭据。
- Linux 每份交接包含 `bot`（64 位小端 x86-64 ELF）、`bot.json`、`build.json`。先在隔离的接收目录检验普通文件、路径无符号链接、`target: "linux-x64"`、合法 ELF 映像及 `toolchain`。用可信构建方登记的 SHA-256 校验二进制，在对局配置中填写 `sha256`，再转入裁判账号只读的暂存目录。不要把评分机暂存目录暴露给上传方写入。
- 接收端应先更新裁判和 EloService，再使用新版构建工具。旧版严格解析器可能拒绝带新增字段的回执；新版继续读取未记录 SDK 和定义摘要的旧回执。
- 裁判加载时重新计算 `bot` 的 SHA-256 并与 `binarySha256` 及配置钉比对。`manifest.json` 记录各席的二进制、源码和回执摘要、平台、工具链与 worker 类型。回执含 `sdkSha256` 和 `definitionSha256` 时一并记录。兼容性依照协议版本和启动握手判断，不用当前工作区的 SDK 覆盖历史记录。
- 源码目录里的二进制、训练脚本、构建脚本按 [提交规范](cpp-submission.md) 拒收；编译器命令行由构建 CLI 固定为 `g++` / `clang++` + `-std=c++20 -O2`，参数不经 shell、环境白名单化，不接受选手提供的 flags、定义或预编译产物。
- 在构建环境先运行 `python3 tools/build-cpp-bot.py --self-test` 验证工具链。评分机无需编译器；接收时检查同一赛季全部正式席位的回执目标（`linux-x64`）与固定工具链版本一致。

## 3. staging 控制权与 cgroups 轻量隔离

- **staging 是主办方资产**：目录只放在组织者控制的根目录下（`runtime/cpp-bots/`），权限为裁判账号只读；bot 进程与选手都不得写 staging。席位启动时裁判把 `bot` 复制进每席私有目录、对执行路径上的字节重算哈希后再启动——staging 原物永不直接执行，换入篡改在子进程创建前被拒绝。
- **每席 cgroups 轻量隔离**（`LinuxCppSandbox`，worker 类型 `cpp-cgroup`）：
  - 以专用低权限非 root 账号运行，清空环境并白名单化最小必要变量（`PATH=/usr/bin:/bin`、`LC_ALL=C`、`HOME`/`TMPDIR`/`TEMP`/`TMP` 指向只读席位目录）；显式仅继承三根匿名管道（stdin/stdout/stderr）。
  - 每席分配独立 cgroup v2 叶子目录（优先读取环境变量 `RA_ARENA_CGROUP_ROOT`，未设置时自动从 `/proc/self/cgroup` 探测可写的兄弟目录或经 `Delegate=yes` 委派的 cgroup）：在 `exec` 执行选手二进制前强制写入 `memory.max`（默认 `workerMemoryMb` 256 MiB）、`memory.swap.max=0`（内核支持时禁用 swap 逃逸）、`memory.oom.group=1` 与 `pids.max=1`（禁止派生子进程/fork 炸弹），并施加 `RLIMIT_CORE=0`、`RLIMIT_STACK=8 MiB`、`RLIMIT_FSIZE=0`。握手完成后裁判复核 `cgroup.procs` 确认子进程确在席位 cgroup 内；席位结束时通过 `cgroup.kill` 整组终止清理，无残留进程或目录。
  - 网络隔离支持环境变量 `RA_ARENA_LINUX_NETNS`（默认 `auto`；可选 `required` / `off`）：启用时在 `exec` 链中复用 `unshare --net` 或 `unshare --user --map-root-user --net` 进入空网络命名空间，阻断外网与回环访问。任一必需隔离环节初始化失败即整席拆除，**无静默降级路径**。
- **验收状态**：`LinuxCppSandbox` 与 `--ranked-cpp` 的 `linux-x64` 门控已接入裁判与 `EloService`，在目标 Linux 裁判机完成 §4 验收清单实机通过后即可排正式 `--ranked-cpp` 局。开发自测在缺少 cgroups v2 写权限的受限本机环境下仍可显式加 `--allow-unsandboxed-cpp`（无沙箱、永不排名）。
- 沿用 [进程协议](bot-protocol.md) 的既有约束：10 秒启动预算、每步 CPU 银行与锁步软/硬墙钟、正式桌 `--trace none`、stderr 流式丢弃、stdout 仅协议行、错误只报类别；公开 `cpp` 席位自测支持本席 trace（`act.log` 记入日志），自测 trace 不泄漏对手。
- 比赛 manifest 登记 `cppMode`（正式局为 `linux-x64-ranked`，自测为 `development`）与各席 `sha256`/`sourceSha256`/`target`/`toolchain`，供复核，不含源码。

## 4. 开放前验收清单（Linux cgroups 轻量隔离）

正式 Linux 裁判机开放 `--ranked-cpp` 前，在目标主机上用专门的低权限非 root 账号逐项实机验证并留档。不得以 `root` 账号或可信 `exe` 旁路生产隔离。在 Linux 构建环境编译合成探针（不是选手程序）：

```bash
mkdir -p runtime/cpp-probe
g++ -std=c++20 -O2 -Wall -Wextra tests/linux-cpp-sandbox-probe.cpp -o runtime/cpp-probe/probe
```

校验该探针的哈希并导入评分机，再用专用非 root 账号运行（如使用专用委派 cgroup 目录，先设置 `RA_ARENA_CGROUP_ROOT`；如需强制要求空网络命名空间，可加 `RA_ARENA_LINUX_NETNS=required`）：

```bash
./RaArena self-test-cpp-sandbox --fixture runtime/cpp-probe/probe
```

| 检查 | 期望 |
| --- | --- |
| 文件读取与只读边界 | bot 读 seat 目录外的敏感系统/用户文件被拒；读自己的 seat 快照可读；对 seat 目录及 `TMPDIR` 写入被拒 |
| 句柄与环境 | 子进程只继承 stdin/stdout/stderr 三根管道，无额外文件描述符泄漏；环境变量已白名单化且无凭据 |
| 网络与 loopback | 无外网访问且本机回环（含 `127.0.0.1` / `::1`）连接均被阻断 |
| 每席隔离 | 多席并发运行互不干扰：私有目录、cgroup、环境变量各自独立；单席崩溃或超限不波及他席 |
| cgroups 内存限制 | 达到 `workerMemoryMb`（默认 256 MiB）提交上限即被 cgroup 终止（无 swap 逃逸），记入对应失败类别 |
| cgroups 进程限制 | `pids.max` 生效，bot 创建子进程或派生辅助进程被拒；席位结束后整组清理，无遗留进程或 cgroup 目录 |
| CPU 计费与权限前提 | cgroups v2 与对应控制器（`memory`、`pids`、`cpu`）就绪；裁判可准确采样 bot 进程 CPU 时间用于每步 `botMs` 裁定 |

未通过任一项，相关批次不排正式局，按开发自测处置。

## 5. 复测流程与自测约定

1. 外部 Linux x64 构建环境产出 `linux-x64` staging，评分机按 §2 登记来源、校验并导入。Windows 产物不进入正式复测目录或配置。
2. 复测配置：参赛席 `{ "kind": "cpp", "path": "<staging>" }`；允许 `native-easy`/`native-medium`/`native-brutal` 引擎内置 AI 席；**不设 `trustedBots`、不加 `--allow-exe-bots`、不含 `exe` 席位**。主办方 Buro、NexGen、Vanguard 陪练仅用于不排名的本地自测，不进入正式复测配置。
3. 正式运行：`--engine vera --mode headless --timing lockstep --ranked-cpp --trace none`，不加 `--no-cpu-limit`；`manifest.json` 须含正式排名标记与 `ranked: true`。
4. 开发自测：不加 `--ranked-cpp` 的跑局（`cppMode: "development"`）用于功能验证，默认同样走 cgroups 轻量隔离，可开 `--trace own` 查看公开 `cpp` 席决策与 `act.log`；在无 cgroups v2 写权限的受限 Linux 本机环境可显式加 `--allow-unsandboxed-cpp` 做可信功能自测。开发自测**均不排名**，不得作为验收证据。
5. 选手可自行决定是否使用机器学习。采用模型的选手与其他外部席位遵循相同的[计时规则](bot-protocol.md#计时限制和弃权)。

## 6. 公开陪练

公开 1v1 陪练基准为 VERA20K 0.5.4 内置 medium AI、brutal AI、Vera AI 和主办方提供的 Buro、NexGen、Vanguard。Vera AI 的开局资金、采矿收入和出售退款与玩家相同，medium 和 brutal 保留难度加成；Buro、NexGen、Vanguard 是可信进程陪练，与选手同规则，无经济加成，仅用于不排名的本地自测。构建、配置与四图自测说明见 [陪练部署指南](sparring-deployment.md)。

## 长期天梯的地图配置

使用[天梯 Elo 配置模板](../examples/ladder/elo-service.example.json)，保留 `longTermLadder: true`。第一赛季的 `examples/elo-service.example.json` 仍沿用历史赛制。先把模板复制到维护侧，替换 `maps` 与 `mapModes` 中四个示例绝对路径，分别绑定两张标准图和两张海战图。不要将实际路径、文件或名单写入公开材料。

公开图使用[地图表](../examples/ladder/maps.json)中的原始文件名。EloService 在构建时嵌入该表，更新后需重新构建。上线前使用配套主机的 `map-info --name FILE --ra2-dir DIR` 检查公开图包含指定点位，隐藏图必须只有相对的 0、1 两个点。启动时校验 8 张图与绑定模式，调度时随机选合法对角线和方向，计分前核对回执的两席点位。对外只展示四张公开图和隐藏图数量，原始对局和回放限维护侧访问。
