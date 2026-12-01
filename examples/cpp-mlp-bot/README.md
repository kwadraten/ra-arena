# cpp-mlp-bot（C++20 小型 MLP 决策样例）

在 [minimal-cpp-bot](../ladder/minimal-cpp-bot/) 相同的游戏规则闭环
（deploy → place → produce → attack，能开基地、能运营、能交战）之上，
把"选择哪条候选动作"从硬编码建造序列换成一个小型全连接网络打分：

- 网络：16 输入 → 24 隐藏（tanh）→ 1 输出（候选动作效用分）；
- 输入特征：kind/category 标志、资金、低电、型别弱 hash、己方建筑/单位
  /可见敌规模、相对集结点坐标、对象血量、偏置（共 16 维）；
- 权重：全部 `constexpr`，确定性伪随机初始化（`pseudo_weight`/`pseudo_bias`）。

## ⚠ 重要声明

**权重从未在任何对局数据上训练，也未做过对抗增益测试。** 当前网络输出
只是确定性的非线性函数，不保证比 fallback 规则强；它只是"可运行、可消融"
的骨架。真实使用请替换为训练产物并回归验证。

## 消融

`main.cpp` 顶部 `constexpr bool USE_MLP`：

- `true`：produce/attack 候选经 MLP 打分（同类建筑 ≤3 的工程上限仍保留，
  防止未训练网络无限爆建筑）；
- `false`：完全回退到与 minimal-cpp-bot 相同的手工优先级规则
  （建造序列 / 矿车保底 / 见敌就打），便于对照增益。

## 文件与协议

`bot.json`（`language:"cpp"`、`sources:["main.cpp"]`、`sides:[0..9]`）、
`main.cpp`。SDK `ra_arena_bot.hpp` 由 `examples/cpp-sdk/` 提供，构建时
经 include path 注入，本目录不重复存放。本地构建：
`g++ -std=c++20 -O2 -I ../cpp-sdk -o bot main.cpp`（C++20）。
