# RA Arena 陪练基准

本目录保存随仓库版本化的陪练源码。当前 1v1 陪练基准为 VERA20K 0.5.4 内置 medium AI、brutal AI、Vera AI，以及主办方提供的 Buro、NexGen、Vanguard 陪练。

- **VERA20K 0.5.4 内置 AI**：在配置中使用 `native-medium`、`native-brutal`、`native-vera`（或 `nativeAiDifficulty: "vera"`），参考 [遭遇战配置](../examples/cpp-vs-brutal.json) 与 [Vera AI 配置](../examples/cpp-vs-vera.json)。Vera AI 的开局资金、采矿收入和出售退款与玩家相同，medium 和 brutal 保留各自的难度加成。
- **Buro**：独立的 Rust 陪练工作区，源码、构建和测试说明见 [Buro 说明](rust/buro/README.md)。与选手同规则，无经济加成。
- **Vanguard**：从 VERA20K 上游提取并适配的 Rust 陪练，源码、构建和署名见 [Vanguard 说明](rust/vanguard/README.md)。与选手同规则，无经济加成。
- **[NexGen](rust/nexgen/README.md)** 是 Linux x86-64 上独立运行的原生陪练，使用公开静态地图和本席视野，没有经济加成。为遵守竞技场规则，移植版未引入原版困难 AI 对游戏宿主的修改。详见[移植范围与限制](rust/nexgen/README.md#移植范围与限制)。

完整自测配置与复现步骤见[陪练部署指南](../docs/sparring-deployment.md)。构建输出放在 `runtime/`，对局结果、日志和回放放在 `runs/`，均不提交。
