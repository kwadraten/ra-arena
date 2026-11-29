# 尤里磁电牵制

依据 [CnCNet 玩家指南](https://forums.cncnet.org/applications/core/interface/file/attachment.php?id=52919&key=58b346e4a216d14b9391e8548a3ef38c) 的 Yuri 开局与 Sov vs Yuri 小节：奴隶矿场提供收入，盖特坦克掩护，心灵感应器解锁磁电坦克后威胁敌方矿车。`magnet-raid.lua` 根据当前合法攻击候选选矿车、基地车等目标；视野消失不等于目标已经被击毁。后续科技与飞碟取决于收入和防空。

B2 尤里镜像（`--cases magnet-raid`），`runs/human-meta-magnet/` 两个出生位都在己方单位表中出现过 `TELE` 和 `YTNK`，但都输给 Iron。该组没有保存逐步视野；不能从最终单位类型表推出成功拖走了几辆矿车。要验证动作效果，使用 `--trace own --observe opponent` 保留陪练视角。
