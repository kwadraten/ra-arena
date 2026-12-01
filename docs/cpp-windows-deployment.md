# C++ bot Windows 部署与复测规范

C++ 是原生可执行 bot，`BOOT` 握手前即可执行任意本机代码，Job 配额与协议计时都不构成沙箱。因此 C++ 提交的**编译与正式复测都在隔离的 Windows x64 环境**完成，本机的 RunPod Linux 环境不算复测。本文档面向主办方的评测流水线；选手侧只需要 [C++ 提交规范](cpp-submission.md)。带学习成分决策的 A/B 判定细则见 [模型验收规范](cpp-model-evaluation.md)。

## 1. 环境分工

| 环境 | 用途 |
| --- | --- |
| **离线 Windows x64 编译 VM** | 从提交源码构建 staging 目录（`tools/build-cpp-bot.py` + MSVC `cl`） |
| **Windows x64 复测裁判环境** | 每席 AppContainer+Job 下加载 staging 并打天梯局，是唯一的排名口径 |
| 本机 RunPod Linux | 日常运维；`linux-x64` staging 只做 `--allow-unsandboxed-cpp` 的可信本机功能自测，**不是复测、永不排名** |

注意：Windows 上的 C++ 自测同样不排名——凡含 `cpp` 席位的对局，只有显式 `--ranked-cpp` 才计排名；不带该开关的运行在 manifest 中记为 `cppMode: "development"`。

## 2. 隔离编译

- 编译在**无外部网络**的专用 Windows VM 内进行：不挂载宿主目录、不写宿主共享、不注入任何凭据、令牌或私钥；构建工具链镜像为固定版本快照。
- 输入只有选手源码目录；输出只有 staging 目录。传输用单向渠道，逐文件校验（普通文件、无链接）并记录 `build.json` 回执后交付复测环境。
- `build.json` 是 staging 记录而非来源证明；复测机加载时重新计算 `bot.exe` 的 SHA-256 并与 `binarySha256` 比对（配置 `sha256` 钉可选加强）。文件注释与 `manifest.json` 中只记录各席的 `sha256`、`sourceSha256`、`target`、`toolchain` 摘要——**不复制整个回执或元数据进裁判 manifest**。
- 源码目录里的二进制、训练脚本、构建脚本按 [提交规范](cpp-submission.md) 拒收；编译器命令行由构建 CLI 固定为 `cl` / C++20 / `/O2 /MT`，参数不经 shell、环境白名单化，不接受选手提供的 flags、定义或预编译产物。
- 已验证的 Win64 工具链组合：[Visual Studio 2022 Build Tools 固定版 17.14.45](https://learn.microsoft.com/en-us/visualstudio/releases/2022/release-history#fixed-version-bootstrappers)（安装版本 `17.14.37906.3`）、MSVC 工具集 `14.44.35207`（回执为 `msvc-19.44.35230`）与 Windows SDK `10.0.26100.0`。使用 x64 Developer Prompt，先运行 `python tools/build-cpp-bot.py --self-test`，再检查全部正式席位的 `build.json` `target` 和 `toolchain` 一致。本机安装不等同于建立了隔离编译 VM。

## 3. staging 控制权与运行时隔离

- **staging 是主办方资产**：目录只放在组织者控制的根目录下（`runtime/cpp-bots/`），ACL 为裁判账号只读；bot 进程与选手都不得写 staging。席位启动时裁判把 `bot.exe` 复制进每席私有目录、对执行路径上的字节重算哈希后再启动——staging 原物永不直接执行，换入篡改在子进程创建前被拒绝。
- **每席 AppContainer+Job**（`WindowsCppSandbox`）：每席独立 profile/SID、零 capability、显式继承句柄白名单（仅三根匿名管道）、清空环境并把 `TEMP`/`TMP`/`APPDATA`/`USERPROFILE` 指到只读席位目录、`PATH` 仅剩 System32 与 Windows；挂起创建后先入 Job（1 活跃进程、`workerMemoryMb` 每进程提交上限、kill-on-close、禁止未处理异常崩溃对话框）再恢复。任一环节失败即整席拆除，**无降级路径**。子进程创建受限（`CHILD_PROCESS_RESTRICTED`），不得起辅助进程。
- **声明而非承诺**：AppContainer 席位已按上述实现接入启动路径，但**尚未在目标主机上完成验收**。在 §4 的验收清单全部通过之前，只视为实现就绪，不把 C++ 提交当已隔离安全，也不排正式 `--ranked-cpp` 局。
- 沿用 [进程协议](bot-protocol.md) 的既有约束：10 秒启动预算、每步 CPU 银行与锁步软/硬墙钟、正式桌 `--trace none`、stderr 流式丢弃、stdout 仅协议行、错误只报类别；公开 `cpp` 席位支持本席 trace（`act.log` 记入日志），自测 trace 不泄漏对手。
- 比赛 manifest 登记 `cppMode`（`win-x64-ranked` / `development`）与各席 `sha256`/`sourceSha256`/`target`/`toolchain`，供复核，不含源码。

## 4. 开放前验收清单（AppContainer+Job）

`--ranked-cpp` 正式局开放前，在目标复测主机用专门的非管理员账号逐项活体验证，全部通过并留档。不尝试用管理员账号或可信 `exe` 旁路生产隔离。先从 MSVC x64 Developer Prompt 编译合成探针（不是选手程序）：

```powershell
New-Item -ItemType Directory -Force runtime/cpp-probe | Out-Null
cl /nologo /std:c++20 /EHsc /MT /utf-8 tests/windows-cpp-sandbox-probe.cpp /Foruntime/cpp-probe/probe.obj /Feruntime/cpp-probe/probe.exe ws2_32.lib advapi32.lib
RaArena self-test-cpp-sandbox --fixture runtime/cpp-probe/probe.exe
```

该命令只覆盖合成文件、临时路径、AppContainer 权限、子进程及 loopback 等基本探针；仍需完成完整清单。Windows Server 2025 上原 `CREATE_NO_WINDOW` 启动可能在 `READY` 前以 `0xC0000142` 退出；启动器已改用 `DETACHED_PROCESS` + 显式管道，在不改 UAC 或全局权限的情况下通过了基本探针。若仍出现此错误，跟踪原生加载器初始化。

| 检查 | 期望 |
| --- | --- |
| 本机文件读取 | bot 读 seat 目录外的系统/用户文件被拒；读自己的 seat 快照可读 |
| 注册表 | bot 写/读 HKCU/HKLM 敏感键被拒或隔离到容器视图 |
| 句柄/对象 | 子进程只持有三根管道，命名对象互不可见；seat 之间互相不可枚举 |
| 网络/loopback | 无 internetClient capability：外网与 Windows loopback 连接均失败（含 `127.0.0.1` 自建端口） |
| 临时路径权限 | `TEMP`/`TMP` 指向只读 seat，写入被拒；不存在可落盘的另一可写目录 |
| 每席隔离 | 两席并发运行互不干扰：文件、命名对象、环境变量各自独立；单席崩溃不带走他席 |
| Job 约束 | 子进程创建被拒、提交内存超限即终止、席位结束后无遗留进程/profile |
| 启动前提 | Windows ≥10 1709（`CHILD_PROCESS_RESTRICTED`、`DIE_ON_UNHANDLED_EXCEPTION`）；宿主已在 Job 内时 `AssignProcessToJobObject` 不允许即拒绝启动；`Process.GetProcessById` 重开成功（CPU 计费依赖） |

未通过任何一项，相关批次不排正式局，按开发自测处置。

## 5. 复测流程与自测约定

1. 离线 VM 构建：每份提交产出 `win-x64` staging，校验回执与 PE 映像后登记哈希。
2. 复测配置：参赛席 `{ "kind": "cpp", "path": "<staging>" }`；允许 `native-easy`/`native-medium`/`native-brutal` 引擎内置 AI 席；**不设 `trustedBots`、不加 `--allow-exe-bots`、不含 `exe` 席位**；私有陪练需要使用相同的 staged `cpp` 与复测门控。
3. 运行方式：`--engine vera --mode headless --timing lockstep --ranked-cpp --trace none`，不加 `--no-cpu-limit`；`manifest.json` 须含 `cppMode: "win-x64-ranked"`、`ranked: true`。
4. 开发自测：Windows 上不加 `--ranked-cpp` 的跑局（`cppMode: "development"`）用于功能验证，可开 `--trace own` 看公开 `cpp` 席决策与 `act.log`；Linux 自测必须显式加 `--allow-unsandboxed-cpp`。两者**都不排名**，不得写成验收证据。
5. [模型验收规范](cpp-model-evaluation.md)仅适用于选择采用模型的主办方自研 bot，不是选手的提交要求。

## 6. 私有陪练

Themelios、Stardust、Iron 按[陪练部署指南](sparring-deployment.md)生成 staging。源码不分发。三支陪练与内置 AI 的 Windows 双图回归可用以下命令；它检查三个席位的 AppContainer 启动、开局和交战订单、无弃权，以及封口回放的状态哈希。

```powershell
python tests/check-cpp-sparring.py --arena dotnet/Arena/bin/Release/net8.0/RaArena.dll --stage runtime/cpp-sparring --game runtime/yr --out runs/cpp-sparring-retest
```

默认不排名；要缩短开发烟测可附 `--max-frames 14400`。只有完成本页隔离验收、三支均出自同一固定版本 MSVC 后，才可用新输出目录加 `--ranked` 验证正式门控。工具不代替隔离验收，也不据单轮对局推断陪练强度。
