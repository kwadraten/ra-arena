# Citadel

RA Arena S2 的法国（国家编号 `2`）C++20 bot。

| 模式 | 赛图 | 作战重点 |
| --- | --- | --- |
| `yr:battle` | 冰天雪地 | 依快攻信号调整 GI、碉堡与火箭飞行兵；守住矿车后存钱转战车厂，沿最近的敌军来路反推。 |
| `yr:meatgrind` | 埃及之旅 | 早兵营和互相掩护的碉堡扛步兵潮；遇早期装甲改用重装大兵、巨炮与坦克。 |
| `yr:navalwar` | 海啸 | 早期侦察岸线，按可见水面选船厂；舰队反潜和防空协同，航母压制敌港，两栖单位清理岸上目标。 |
| `yr:megawealth` | 深水炸弹 | 船厂和登陆艇优先，工程师提前到岸边会合、分头争油；用油井收入支撑跨海清场。 |

构建（从 Arena 包根目录执行，输出目录须尚未存在）：

```sh
python3 tools/build-cpp-bot.py --bot bots/citadel --out runtime/cpp-bots/citadel
python3 scrimmage.py navalwar vanguard --bot runtime/cpp-bots/citadel --side 2 --enemy 8 --swap
```

Bot 通过官方 SDK 接入 v2 JSON Lines，根据本席视野、公开的模式与规则、当步候选和单位能力决策。几何位置与任务状态保存在本局内存；发令时使用当步的对象别名。各模块共同经过一个仲裁器，去重生产通道和对象指令并遵守本步上限。海豹与谭雅使用 C4 前，还会检查目标可见性、接触距离和岸线通行。
