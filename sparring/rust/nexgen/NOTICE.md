# NexGen · RA Arena 移植说明

This is a modified version of NexGen for RA Arena, last updated 2027-01-02. Distributed under GNU GPL version 3. The original copyright and license notices remain in force. The software comes without warranty to the extent permitted by applicable law. See [LICENSE](LICENSE).

## 来源

- [NexGen](https://github.com/BringMe-The-Horizon/NexGen/tree/ccf1bc8709245004c12434c5b4c24e7bb8fd08f5) 的 `bot/rust`、`bot/native`、`YURI` 和 `tools/ra2yrcpp-src`。感谢原作者 [BringMe-The-Horizon](https://github.com/BringMe-The-Horizon/NexGen)（哔哩哔哩 @ [**TokidoSaya_彩**](https://space.bilibili.com/639738333/?spm_id_from=333.788.upinfo.detail.click)）开放源码。[原视频](https://www.bilibili.com/video/BV1EU2ezhENP)由作者发布。保留了 [YURI 许可](YURI/LICENSE.md)、[ra2yrproto 许可](bot/rust/ra2yrproto/LICENSE) 及相同文本的 [GPLv3](LICENSE)。[上游说明](https://github.com/BringMe-The-Horizon/NexGen/blob/ccf1bc8709245004c12434c5b4c24e7bb8fd08f5/README.md)列出了第三方项目。
- 感谢 shmocz 的 [ra2yrcpp](https://github.com/shmocz/ra2yrcpp) 和 [ra2yrproto](https://github.com/shmocz/ra2yrproto)。沿用 NexGen 中的协议定义以及可独立运行的矿车、主工厂选择、出售预测头文件和配套测试。
- `readers/` 取自 [RA Arena 同版离线读图工具](https://github.com/kwadraten/ra-arena/tree/9b410e9b71e775a3a8682fc071ff10bd67b15e29/sparring/rust/ares/research/rules)，按 GPLv3 分发。规则和地形在本地从用户的游戏安装中读取。
- 构建依赖以 `bot/rust/Cargo.lock` 为准。各依赖的权利和许可由其原作者保留。没有打包 Windows 客户端、原版游戏程序、资源、地图或其他选手的可执行文件。

## 2027-01-01 的修改

- 用 Linux 构建脚本、独立 Cargo 工作区和本席标准输入输出入口替代 Windows 进程连接与界面。保留原协议数据结构，替换宿主读取和下单接口。在 `queue.rs` 中分离原 `live.rs` 的延迟出售处理。
- 在 `bot/rust/src/arena/` 和 `brain/arena.rs` 中适配公开信息、规则覆盖、路径估计、占地、生产交付、指令回执和策略表选择。移植版不会改动裁判或读取引擎内存。
- 在 `brain/` 内调整原生库加载、现金统计输出、扫描调度、开局地形分类、编队、选址和扩张反馈。为可选困难开局增加前置求解，保留原始策略表。普通模式沿用原固定建造逻辑。
- 新增移植版专用的对位推断、基地迁移跟踪和持续侦察。开局地理信息与当前可见对象分开维护。侦察和未接敌时的编队推进沿用生产、任务预留及下单接口。上游工作簿未改动。
- 新版裁判可选用 `identity-v1`，按本席生产实例确认任务交接。取消、回执缺失或事件断档时不把任务交给同型的其他单位。
- 在首座船厂的选址与侦察间共享岸边候选点，海战模式可由舰艇继续探索。标准战保留空中侦察。
- 复用同一出发格、移动类型和起步方式下已经搜完的距离场，避免在岛战中反复搜索隔海警戒点。
- 离线读图时依据地图高程、地表与 `CliffBackImpassability` 估算崖后禁行格。本席新观察到的坡型改变通行时，刷新上游导航图。
- 侦察员遇到同样安全、同样近的出口时优先保持撤离方向。步兵推进先检查目标区域是否完全被防御塔覆盖，保留受火单位撤出路径。护卫犬优先验证原编队是否仍然可达。
- 锁步对局由本席回执按逻辑帧统一处理生产超时。上游实时客户端使用的独立两秒计时只保留在其离线测试中。
- 优化 `brain/march.rs` 的绕行搜索和 `brain/fire.rs` 的威胁距离计算。固定本席 Rayon 工作线程数为一，稳定现金计算和诊断列表的遍历顺序。
- 在 `bot/native/arena_services.cpp` 中接入跨平台计算代码。矿车调度、紧急出售、维修、主工厂和超武只从本席观测取得输入。移植测试使用本地计算库，新增合成场景与复跑脚本。

## 2027-01-02 的修改

- 新增 `brain/jump.rs`。陆路距离、射击选位、行军与基地车路线共用跳点搜索（JPS），地形变化后重建邻接表，建筑占用变化后刷新通行掩码。射击查询按敌方炮塔的射程标出必须逐边验证的区域。
- `brain/march.rs` 对共用行军路线保留等长路径的选点顺序。对存在多个等距最近格的请求，继续按原有距离场的顺序选点。
- `brain/march.rs` 的增量 Dijkstra 将直行、斜行两种固定代价分别放入先进先出队列，其他边仍用最小堆。搜完同一距离的候选格后按坐标打破平局。
- `brain/timing.rs` 在一次本席观测内复用射击位置与路线。只有原始射手、原始目标和避炮要求均相同才复用完整结果。推演中的单位副本重新求解。
- `arena.rs` 跳过上游巨炮闲置转向指令 `0x71` 的规划。竞技场的 `turret_fire` 会实际攻击地格，不能代替单独转向。原有转向模块及其测试随源码保留。

## 来源核对

用 `audit_port.py` 对照未改动的上游检出目录和当前构建的 Rust 依赖文件，可核对全部上游 bot 文件、工作簿与原始头文件。文件清单仅证明源码覆盖。
