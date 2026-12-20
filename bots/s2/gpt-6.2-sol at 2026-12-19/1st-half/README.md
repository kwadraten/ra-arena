# Citadel

RA Arena S2 的法国（国家编号 `2`）C++20 bot。

| 模式 | 赛图 | 作战重点 |
| --- | --- | --- |
| `yr:battle` | 冰天雪地 | 采矿和机动部队起手，依对手编成补反甲、防空及后期攻城。 |
| `yr:meatgrind` | 埃及之旅 | 利用巨炮的射界和机动兵力争夺交战位置。 |
| `yr:navalwar` | 海啸 | 按可见水面和建筑邻接选船厂；岸线受限时用两栖机器坦克和海豹先取得接触，舰队会合后推进。 |
| `yr:megawealth` | 深水炸弹 | 以海空侦察打通岛屿之间的路线，可经登陆艇运送工程师争油，保留跨海清场的预算。 |

构建（从 Arena 包根目录执行，输出目录须尚未存在）：

```sh
python3 tools/build-cpp-bot.py --bot bots/citadel --out runtime/cpp-bots/citadel
python3 scrimmage.py navalwar vanguard --bot runtime/cpp-bots/citadel --side 2 --enemy 8 --swap
```

Bot 通过官方 SDK 接入 v2 JSON Lines，根据本席视野、公开的模式与规则、当步候选和单位能力决策。几何位置与任务状态保存在本局内存；发令时使用当步的对象别名。各模块共同经过一个仲裁器，去重生产通道和对象指令并遵守本步上限。
