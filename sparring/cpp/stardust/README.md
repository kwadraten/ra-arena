# Stardust — RA Arena C++20 v2 陪练

这是 RA Arena 的 C++20 基准陪练，不是《星际争霸：母巢之战》原 bot 的源码移植或分支。设计参考 [Bruce Mackenzie Nielsen 的 Stardust](https://github.com/bmnielsen/Stardust/blob/24da290a779ef6f4cd85b47566a1bfd8a58bdb20/README.md) 的局部编队和战斗评估，以及[早期版本的地形卡口防守](https://github.com/bmnielsen/Stardust/commit/c82a5bcf7369c734c60804bc57c44007759f45c5)和[沿敌前缘保持战斗距离的观察](http://satirist.org/ai/starcraft/blog/archives/948-new-bot-Stardust.html)。上游 README 说明原项目采用带附加条款的 MIT 许可，分支未经作者书面同意，不得提交至 StarCraft AI 竞赛。本实现没有复制上游代码，不依赖 BWAPI、BWEM 或 FAP，也没有移植 Protoss 的宏观打法。

- **编队与前线：** 按位置和移动域划分小队；近基地时优先响应入侵，小群掩护基地或并入主力。遇敌时对比推进与原地接战，决定推进、保持射程线或撤退。脆弱且正在受威胁的个体可先撤。
- **局部模拟与集火：** 用附近可见单位和共享的射程、血量、价格、对目标类型的效果，执行七轮近似的同时移动和交火。下令时偏好有效克制、射程内威胁和残血目标，并按本步已分配火力抑制过量集火；不把模拟当作精确的武器、弹道或游戏帧复刻。
- **地形与侦察：** 在小范围内按采样地格做代价搜索，考虑已见障碍、射程威胁及拥挤。不把未采样格当作可走，也不请求不可见坐标。在无接触时单派一名健康的前锋探查采样边缘。跨步只保存见过的格子和短期空间记忆，不保存对象别名。
- **经济与接口：** 使用 [ra_opening.hpp](<../shared/ra_opening.hpp>) 与 [ra_knowledge.hpp](<../shared/ra_knowledge.hpp>)，沿用 Iron → Themelios 的红警领域参数和共享开局。只消费 C++ v2 公开观测，订单共用 `Orders` 预算和冲突检测。标注阵营编号 0–4。

本地编译示例（从仓库根目录运行；`-o` 指向临时目录）：

```powershell
zig c++ -std=c++20 -O2 -I examples/cpp-sdk -I sparring/cpp/shared sparring/cpp/stardust/main.cpp -o "$env:TEMP/ra-stardust.exe"
```
