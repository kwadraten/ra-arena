# RA Arena 陪练基准

本目录版本化保存可复现的 C++20 陪练源码：

| 陪练 | 策略 |
| --- | --- |
| [Themelios](cpp/themelios/) | 旧 RA Arena Iron 的 C++ 移植，兼顾经济、战线与残局搜索 |
| [Stardust](cpp/stardust/) | 独立实现的编队、局部战斗估算与地形机动 |
| [Iron](cpp/iron/) | 独立实现的多线骚扰、单兵行为和专家竞价 |

[共享领域知识与协议工具](cpp/shared/)供三支陪练复用。它们不是选手提交。按[构建和双图复现指南](../docs/sparring-deployment.md)构建 Win64 暂存产物并运行七席基准。二进制放在 `runtime/`，结果、日志和回放放在 `runs/`，均不提交到 Git。
