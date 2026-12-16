# 建筑顺序、出售和免疫

在仓库根目录复验。规则来源和版本同 [README](README.md)。仅对原版配置和当前 VERA20K 语义作判断。地图或模式覆盖后需重新验证。

```powershell
python -B -m unittest discover -s sparring/rust/ares/research/rules
python -B sparring/rust/ares/research/rules/check_buildings.py ini/rulesmd.ini third_party/vera20k/tools/spatial_oracle
# 加 --details 逐项查看基线、完成时刻、剩余 HP、供电变更和各顺序
python -B sparring/rust/ares/research/rules/rules_model.py ini/rulesmd.ini --pair DESO DRON
# 可选，$sim 是按 verification/README.md 准备的本机模拟器测试程序
& $sim --include-ignored 'world::building_sale_oracle_tests' 'production_sell::captured_building_sale_tests' 'techno_ai_selfheal_tests::the_heal_stops' 'techno_ai_selfheal_tests::only_infantry' 'original_signed_health_power_corpus' 'superweapon::paradrop::tests'
```

## 为什么目标顺序会反转

[compare](buildings.py) 以实例 ID 而非建筑种类枚举，最多五个目标的全排列，也接受限制齐射次数、回头补打和切换延迟。对照为同一初始状态不攻击。记录到观察窗末对方少完成的产品原价总和、完成帧、缺电帧和剩余建筑。推迟到窗外与永久损失必须分开。建筑自身价格、已付队列退款、己方损失、未来收益均未计入该指标。

[固定情景](check_buildings.py) 中 P 为 GAPOWR，W 为 GAWEAP，B 为 GAPILE。三者满血，另有固定负载 150。W 连造 MTNK，B 连造 GGI，初始进度分别为表中数值和 0，每件 54 步，距下一步各 12 和 4 帧。每 30 帧对单目标造成假设的 100 点净伤，首击第 0 帧，切换无额外耗时。这里只控制顺序，未指定攻击者。末列先打 P 一次再打 W、B、P。每行还有一个无攻击基线。

|外部供电|W 进度|观察帧|PWB|PBW|WPB|WBP|BPW|BWP|P 一次后 WBP|
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
|0|25|600|1100|1500|700|1100|800|800|1100|
|200|25|600|0|400|700|1100|800|800|700|
|0|32|600|400|800|0|400|800|800|1100|
|0|32|300|1100|1100|0|0|1100|400|700|

第一行 P 受一次伤后发电降到 173，低于总负载 185。先降低产速再拆兵营可阻止两名 GGI 和一辆 MTNK 完工。第二行备用供电让整段停电收益消失。第三行拆完 P 再转火会放出正在生产的坦克，打一次就转火可以赶上。第四行说明短窗可能偏向只是延迟完工的方案。输出顺序固定为表中七列，脚本共 12 组、84 个攻击方案。

发电按 [power_system.rs](../../../../../third_party/vera20k/src/sim/power_system.rs) 的正功率与血量比例截断计算，耗电建筑存活时维持全额负载。拆掉耗电建筑可能恢复供电。power_health.json 中 63 条在线、正功率、正常 HP、无额外贡献的适用样本吻合。按 [换主与电力更新](../../../../../third_party/vera20k/src/sim/world/sim_house_ownership.rs) 和 [工厂时钟](../../../../../third_party/vera20k/src/sim/production/factory_lifecycle.rs) 保留已启动的倒计时，后续步长用 [经济模型](ECONOMY.md) 重算。

**待实局验证**。模拟规定同帧先扣血再生产，立即重估电力，资金充足，单工厂独占队列，完工立即续单，无出厂堵塞、维修、干扰或重建。18 项引擎测试覆盖出售、发电、治疗与伞兵的局部逻辑，不能证明整段顺序。下一轮应固定地图、种子、出生位、阵营和观察窗，分别重放无攻击、全排列和提前转火，对齐受伤帧、重估帧、实际出厂、余额与己方损失，逐项解释首次偏离。多工厂要先验证队列接管，再考虑生产加速损失。矿场看下一次卸矿与备用路径，建造厂看重建窗口，科技前置看失去后能否续单，防御和超级武器看断电期间避免的损失。尚未实现这些顺序的计分，不给它们默认零值。

## 出售的概率树

[换主](../../../../../third_party/vera20k/src/sim/world/sim_house_ownership.rs) 对建筑设置 HasBeenCaptured。[乘员抽取](../../../../../third_party/vera20k/src/sim/crew_survival.rs) 的原版特殊工程师分支要求从未被占领且 Factory=BuildingType。原版普通乘员与技师都不是工程师。故直接接管后卖掉，通过该分支再获得工程师的概率为零。重新部署生成新对象、乘客释放、其他来源的工程师与自定义乘员表均需另查。

对正常出售，给定实际退款 R 和当前拥有者阵营除数 D，乘员数为 clamp(floor(R / D), 1, 5)，曾换主时 D 加倍。无乘员、禁止幸存、无对应阵营或零除数时为零。未换主建造厂每次抽取的阈值为 25/100，最多选中一个工程师。独立均匀抽取近似下，至少选中一次的概率为 1−(3/4)^n。给定退款 1500，盟军、苏军、尤里分别抽 3、5、2 次，概率约 57.81%、76.27%、43.75%。这只是选中概率。落地失败也会消耗名额，后续还要乘上条件存活、抵达、可接管和成功出售概率。固定种子下随机流有状态，不能把每次转移当成独立重掷。

building_sale.json 全部 26 行的乘员数和工程师数量上限吻合。该集合有换主普通建筑和未换主建造厂，缺少两条件交叉场景。换主建造厂的零概率由源码条件与合成测试支持，未实测其频率。

## 免疫和科技建筑

- [类型免疫](../../../../../third_party/vera20k/src/sim/combat/damage/mod.rs) 对辐射、心灵伤害和毒素分别匹配。心灵控制另走 [控制判定](INTERACTIONS.md)。三个控制者对 HARV、CMIN、SMIN、DRON 均被阻止，MTNK 为正对照。DRON 对原版辐射束、爆发、地表辐射具备类型免疫，[地表接收器](../../../../../third_party/vera20k/src/sim/combat/receiver_radiation.rs) 还有动态条件。原版矩阵 10 个方向命中辐射免疫。没有覆盖全部动态能力、附带效果。ImmuneToVeins 仅记录。
- CAOUTP 提供 UnitRepair 和 HoverMissile。维修需到达并获准进入，不能按全军自动回血估值。CAAIRP 提供通用 ParaDropSpecial，名义充能 4 游戏分钟。[按阵营选载荷](../../../../../third_party/vera20k/src/sim/superweapon/paradrop.rs)，盟军 6 E1、苏军 9 E2、尤里 6 INIT。美国专属空降另算。未推算飞机存活、实际落地或维修吞吐。
- CATHOSP、CAHOSP 各增加 1 点步兵自愈计数。CAMACH 增加载具计数。按 [自愈分支](../../../../../third_party/vera20k/src/sim/world/techno_ai/common_body.rs)，符合条件且存活、持续持有的目标分别每 50 帧恢复 20、每 75 帧恢复 5，按计数叠加且不超过缺血。按全局帧对齐，换主和受伤需分段。五种建筑均可占领、不可直接出售。计价时应按可达、受伤、实际持有和生效窗口计算边际收益。
