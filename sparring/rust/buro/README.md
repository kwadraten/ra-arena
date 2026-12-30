# Buro

Buro 是 RA Arena 的 Rust 陪练，名字致敬 RTS 游戏 AI 研究先驱 Michael Buro。

## 使用方法

在仓库根目录用 Rust 1.98.0 构建。以下命令以 Linux 为例。

```bash
cd sparring/rust/buro
cargo build --release --locked -p buro-bot
cd ../../..
printf 'BOOT\n{"tick":0}\n' | runtime/buro/target/release/buro-bot --wait
```

看到 `ready` 消息中的 `"name":"Buro"` 和空的 `actionIds` 即表示通信正常。

按[部署指南](../../../docs/sparring-deployment.md#buro)准备好裁判、游戏数据、规则文件和本地 C++ 选手后，在《埃及之旅》上对战使用法国的 Buro。

```bash
python tools/scrimmage.py egypt buro --enemy 2
```

## 核心思想

Buro 从军级玩家的对局视频中提炼经验，借鉴 RTS 游戏 AI 论文中的算法，再用对局检验效果。

### 战略层 · 何时扩张，何时出击

根据侦察到的矿车、工厂和出兵情况，用**贝叶斯推断**估计对手的经济、未露面的兵力和进攻意图。用**束搜索**比较扩矿、生产和攻守方案。基地遇袭或主力受挫时，用**蒙特卡洛规划（POMCP）**重新评估出击时机。

### 战役层 · 从哪里打，派多少兵

结合地形和敌军部署选择目标，用**广义兰彻斯特模型**估算战损。把兵种克制、射程、隘口宽度和增援到达时间计入战力，再为主攻、牵制、护航和留守分配兵力。

### 战术层 · 每个单位怎么打

用**非对称微操搜索**集中推演关键单位的集火、走位和撤退，其余单位按既定战术行动。实际战损和任务进度反馈给上层，决定继续推进还是重新集结。
