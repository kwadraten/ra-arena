# Iron — RA Arena C++ 陪练

Iron 是面向 RA Arena 的主办方陪练，默认可用 side 5–8，显示名为 **Iron**。它不是经典 Iron 的移植，也不依赖 BWAPI 或 BWEM。

- **专家竞价**：基地车部署、建筑放置、供电、采矿、生产、维修和单位战术用同一优先队列争夺命令名额。基本开局是部署 → 电站 → 矿场 → 兵营 → 战车工厂；条件允许时补矿场、矿车、工厂，按可见空军压力补防空。基地车暂时不能部署时，从引擎给出的移动候选里选空旷位置尝试重新部署。
- **单位自治**：单位分别根据武器适配、射程、双方局部战力和血量决定交战、撤离、推进、骚扰或守家。两翼偏好矿车等经济目标，中路接纳远程火力；守家预留随基地附近的敌军规模增加。行为切换和发令冷却用于减少反复改令。
- **信息边界**：共享头提供红警兵种知识；侦察只使用当前可见候选或地格，以及可见接触的短时方位和本方走过的区域。不会保存敌方别名或动作 ID 来跨步发令。不做全图寻路、完整交战模拟或海军运营。

设计参考 [BWEM 的 Iron 说明](https://bwem.sourceforge.net/Iron.html) 和 [AIIDE 2019 Iron.zip](https://davechurchill.ca/starcraft/aiide/results/2019/bots/Iron.zip)：仅列目录，并有限查看 `behavior/behavior.h`、`units/expert.h` 接口。未提取或执行归档二进制，未核实上游许可证，未复制上游源码；这里借鉴的是单兵自治与专家优先级的设计思路。

构建需要 C++20、RA Arena C++ SDK 与 `sparring/cpp/shared` 头；主办方可使用 `tools/stage-cpp-sparring.py` 打包，也可从仓库根目录用 Zig 编译单个目标文件：

```powershell
zig c++ -std=c++20 -c -Iexamples/cpp-sdk -Isparring/cpp/shared sparring/cpp/iron/main.cpp -o "$env:TEMP/ra-iron.obj"
```
