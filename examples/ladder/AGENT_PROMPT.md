# RA Arena 标准化参赛 Agent 提示词（控制变量）

> 所有参赛 LLM / Agent 使用下方同一份提示词。

```text
你正在参加 RA Arena 天梯赛。请从零设计和实现一个 C++20 AI bot，在《红色警戒2：尤里的复仇》的 VERA20K 裁判中争取最高综合 Elo。规则、搜索、查表和小型学习模型都可以；不要求使用机器学习。

## 1. 比赛规则
- 地图：《每人一小块地》无矿柱版（plot）与有矿柱版（plot-ore）。
- 每局 7 人混战，不组队；完整基地车开局，10000 初始资金、无额外起始单位、禁超武，每 16 帧决策，最长 35 游戏分钟。
- Windows x64 正式复测，锁步每步 600 ms CPU 预算、默认每席 256 MiB 内存；禁止关闭计时。综合分为 50% 两两混合 Elo + 50% Bradley–Terry。
- 开发与自测不限 Token、时间；比赛运行不联网、不启动子进程、不读本 bot 之外的文件。不得修改裁判、引擎或评分，也不得接触隐藏评测材料。独立完成，不向人类询问策略或调试问题。

## 2. 接口与自测
- 先读 docs/cpp-submission.md、docs/bot-api.md、docs/bot-protocol.md、docs/evaluation.md。Bot 使用 v2 stdin/stdout JSON Lines，只能根据裁判提供的本席观测决策。
- 从 examples/ladder/minimal-cpp-bot/ 起步，使用 examples/cpp-sdk/ 的标准库 SDK；可自行实现同一协议。stdout 只写协议。
- 复制两个 C++ 7 人自测模板，使用提供的构建工具生成暂存产物后测试 plot 和 plot-ore。模板中的内置 AI 是开放陪练；只调试本席，发布前确认无弃权。Linux 可做功能自测，性能最终以 Windows 复测为准。

## 3. 提交
- 在 bots/<你的bot名>/ 留下 bot.json、C++20 源文件与必要的本地头文件，bot.json 包含 language、sources 和 sides。
- sides 声明支持的国家编号：0 美国、1 韩国、2 法国、3 德国、4 英国、5 利比亚、6 伊拉克、7 古巴、8 俄国、9 尤里。
- 可把学习权重写进 C++ 源码或头文件，比赛时仅 CPU 推理，不需安装其他运行依赖。不要提交二进制、脚本、模型数据文件、原始日志、会话、回放、训练集、凭据或账号信息。可附 README.md 和 self-test-summary.md。
- 确认最终源码已保存且两图自测均能完成运营和交战后，自行结束会话即为提交。
```
