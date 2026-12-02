# Iron — RA Arena C++ 陪练

Iron 是面向 RA Arena 的主办方陪练，默认可用 side 5–8，显示名为 **Iron**。它不是经典 Iron 的移植，也不依赖 BWAPI 或 BWEM。

- 建设、生产、工程师任务和陆海空单位战术都进入同一个专家竞价队列。平时先建矿场再建兵营。近邻有工程师抢占风险时，先建兵营并留军犬拦截。
- 各单位按射程、武器效果、局部战力和血量决定交战、骚扰、护航或撤离。机场战机按返航装填时间和在途伤害成组出击。舰艇沿观测到的连通水域制海和岸轰。
- 工程师选取可见油田和机场。隔水目标满足航线条件时，买船、登船、航行和卸载进入竞价，工程师登陆后接手占领。

设计参考 [BWEM 的 Iron 说明](https://bwem.sourceforge.net/Iron.html) 和 [AIIDE 2019 Iron.zip](https://davechurchill.ca/starcraft/aiide/results/2019/bots/Iron.zip)：仅列目录，并有限查看 `behavior/behavior.h`、`units/expert.h` 接口。未提取或执行归档二进制，未核实上游许可证，未复制上游源码；这里借鉴的是单兵自治与专家优先级的设计思路。

构建需要 C++20、RA Arena C++ SDK 与 `sparring/cpp/shared` 头；主办方可使用 `tools/stage-cpp-sparring.py` 打包，也可从仓库根目录用 Zig 编译单个目标文件：

```powershell
zig c++ -std=c++20 -c -Iexamples/cpp-sdk -Isparring/cpp/shared sparring/cpp/iron/main.cpp -o "$env:TEMP/ra-iron.obj"
```
