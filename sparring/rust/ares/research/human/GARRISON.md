# 驻防、临时保护与反驻防

研究对象仅为 YR 普通多人规则及 RA Arena 公开接口。最容易误判的是把驻军、驻车和载客当作同一个命令。**要保护之后还得立刻出门的高价值单位，先证明能主动离开。**

## 人类线索

* [兰博战斗碉堡](https://ra2.com/information/1076666790800936960)的索引列出美国大兵、动员兵、尤里新兵，强调自建战斗碉堡受损可维修。[CNCNZ 苏军新建筑](https://cncnz.com/games/yuris-revenge/new-soviet-structures/)也将其描述为可建的驻军设施。[驻军机制讨论](https://mmlong818.github.io/game-mechanism-library/mechanism/garrison-troops-in-building/)提出集中增益与集中受损的权衡。
* [XWIS 埃及位置手册](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/page-1)的前置碉堡意见针对多人对战。[尤里建筑说明](https://cncnz.com/games/yuris-revenge/yuris-structures/)与[兰博坦克碉堡](https://ra2.com/information/1076674679956131840)可查坦克驻防。应独立核对当前版本、入口和撤出。无法从前置设施经验推出所有单位都能进民房，也没有可靠证据表明原版能在建筑里任选要撤出的步兵。
* [维修车讨论](https://xwis.net/forums/index.php/topic/158791-repair-ifvs/)和[载员复核](FORUM_NOTES.md)提供留出机动路线的替代。论坛部分网页仅核对了索引文本。版权归原作者，未获转载许可，仅做归纳。

## 角色和动作

以下命令名来自[协议](../../../../../examples/cpp-sdk/arena.toml)，每步还须复核[主机动作](../../../../../engines/vera/host/src/actions.rs)、当前归属、可见性、候选和授权。入场时看实际人数、占用、归属与原单位状态，不能把暂时消失直接判为驻防成功。出场时重新绑定可见单位，不沿用临时标识。

|对象|进入|离开|不成立时如何做|
|---|---|---|---|
|中立民房、我方普通驻军房|占据者用 garrison，建筑可占且有空位，非施工、出售或禁入状态。原版只有 E1、E2、INIT 有 Occupier=yes|当前主机未提供普通 Occupants 的自由撤出或点选单兵。引擎对部分建筑有自动释放，不能当作按钮|有反击任务的精英或主力留在外面。对手先入驻已变敌方时绕行或清空后重查|
|苏军 NABNKR|自建、600 HP、钢甲、5 人，仍用 garrison，不用 board。GGI 即使能展开也不具备普通进驻资格|没有普通乘员 unload 路径。可维修时优先修建筑。出售与摧毁是其他事件，不能保证指定人员安全出门|先用一名可闲置步兵，确认交战收益后再增员。若需要频繁轮换，留预备队在外|
|尤里 NATBNK|400、1000 HP、单车。对己方空堡尝试 enter，须经 EntryClickAction::Enter 和 CAN_LOAD。车辆缺省 Bunkerable=yes，LTNK、YTNK 有模拟器实测。TELE、DRON、V3、SMIN、HARV、CMIN、SCHP 和基地车明确不行|主机只在己方碉堡持有本方车辆时提供建筑 unload→EjectBunker。需等车辆实际离开且重新获得操作权|不是普通步兵驻军。空位、转入路线、行动资格和出口均需独立检查。没有实际入堡反馈时退到友军后方|
|FV、HTK、SHAD、BFRT 等载具|用 board，按载具当步动作与容量、SizeLimit、所有权和状态筛选。FV 一位，HTK 五位。普通乘客、Gunner 与 OpenTopped 效果不同|载具用 unload，实际出车位置、能否选中及原任务都需重查|英雄、工程师、间谍和重装大兵不能借普通民房藏身。优先后撤，只有确认能上车、有空位且能撤出时才申请载具|
|维修厂、生化炉、回收厂|维修厂只对合格车辆；入炉按允许的实际交互。recycle 是消耗单位的行为|没有通用的建筑藏身再单独取回接口|医疗、自愈、正常维修、在侧后安全点等待和交替掩护分开比较。不能将回收当成临时撤退|

[主体能力](../../../../../engines/vera/host/src/actions.rs)将 Kind::Garrison 限定为具备 Occupier 且非工程师、间谍，进入己方或中立可驻建筑。host 将该指令交给 CaptureBuilding 命令处理，不等同于工程师占领。[模拟器建筑任务](../../../../../third_party/vera20k/src/sim/world/techno_ai/building_missions.rs)存在普通 Mission_Unload，不能据此虚构 RA Arena 的命令。NATBNK 的建筑 unload 读取 bunker.occupant，和普通建筑的 passenger_role().occupants() 是不同字段。[建筑进入判定](../../../../../third_party/vera20k/src/sim/world/world_orders.rs)还受当前动作、供电、特殊状态和无线电准入限制，未对每种乘员组合做主机闭环。

### 房屋与抢点

[观察代码](../../../../../engines/vera/host/src/view.rs)在 map_objects 生效时可提供普通房容量，自己的可驻建筑可给已驻人数。敌方联系人不公开实际人数。容量 10 不代表房中有 10 人或空房。[敌方血量](../../../../../engines/vera/host/src/contacts.rs)按 5% 向下分档，25 档可能仍高于 25%。[所有权与血量](../../../../../third_party/vera20k/src/sim/passenger.rs)显示原版以实际血量为准，当前 HP 大于零且不高于 ConditionRed=25% 时拒绝新兵。NPatch 对本方有不同处理。民房走 CanBeOccupied 且运行时 TechLevel=−1 的换主与红血释放分支，NABNKR 为 TechLevel=1，不能照搬这条自动释放。若已确认吉凶不明的 25 档，保守停止向内增员。

[释放代码](../../../../../third_party/vera20k/src/sim/passenger/garrison_eject.rs)表明要找到可用出口。原版 Release 在无出口时可能直接损失驻军。PlayerSell 分支可另用内部备用位，不能作为撤退保证。[致命事件](../../../../../third_party/vera20k/src/sim/world/sim_combat_commit.rs)也可能尝试释放驻军。门外被堵、房屋即将被破、被连续范围攻击时，投入更多高价值人员会放大失败损失。

|本机 MAP|完整扫描的可驻设施|候选与反例|
|---|---|---|
|PCOFDUNE|14 座。CAMORR07–10 共 10 座，1000 HP 容 10。CAMSC08 两座，200 HP 容 6。CAFARM06 两座，500 HP 容 5|机场附近两草屋锚点 (48,56)/(57,47)，先派 1 人试占，别因容量大就塞满。自家附近 CAMORR07/08 护矿和保通路另算|
|XMP32S8|0 座|删掉普通抢房分支，比较机动、展开和自建碉堡|
|XHAILMARY|32 座 CAFRMB，每座 50 HP 容 1|网页称无房与原版配置矛盾。仅筛查合法且不易被破的路口，不以一人房当安全避难点|
|TOUROFEGYPT|4 座 CAEGYP02，每座 1000 HP 容 10|四角金字塔锚点 (36,61)、(72,96)、(60,31)、(104,73)。先核实坡口和地层，未必覆盖必经路线|

全部为原始 Structures 中的 Neutral 设施，所列类型均 CanOccupyFire=yes、BaseNormal=no。实际可见性、能否到达、是否变主和当前血量仍是运行时问题。占房不能代替占井延伸。地图哈希见 [OPENINGS](OPENINGS.md)。

## 人数、火力与精英

[武器选择](../../../../../third_party/vera20k/src/sim/combat/combat_weapon.rs)读取轮值人员的 OccupyWeapon 或 EliteOccupyWeapon，缺精英驻防武器时另有回退。RA2 非 YR 模式走建筑自己的武器配置。YR 基准覆盖格数为 5 加上声明 Foundation 短边的一半向下取整，即 1×1 房约 5，2×2、3×3 约 6，4×4 约 7。垂直层、目标占格、升级、实际 InRange 仍需另查。NATBNK 走独立 BunkerWeaponRangeBonus=2，不能套普通房的加法。

[ROF](../../../../../third_party/vera20k/src/sim/combat/rof.rs)与[伤害倍率](../../../../../third_party/vera20k/src/sim/combat/crit.rs)是两个阶段。下表为常规单次完成后、房主倍率 1、无等级额外修正的返回延迟。先把基础 ROF 与 0–2 抖动相加，再整数除驻防人数，最后除以 float32 的 1.2 并截断。伤害按普通房 1.2 倍进入其他修正，不能再将整栋输出乘人数。坦克堡只有一辆，分别用 1.3 的伤害与间隔修正。

|类型|普通/精英配置值|1 人|2 人|3 人|4 人|5 人|6 人|10 人|
|---|---|---|---|---|---|---|---|---|
|E1|30/40|12–14|5–6|4|2–3|2|1|0|
|E2|20/30|16–18|8–9|4–5|4|3|2|1|
|INIT|63/73|12–14|5–6|4|2–3|2|1|0|

0 是公式返回值，不意味着瞬间无限输出。实际有效射击还受目标、指令、动画、后续调度、伤害类型、护甲和射程影响。混编时射击后轮到下一位，其武器参与本次重装。普通版击杀经验也可能计给下一位，修复标志和 NPatch 可改为实际射手，[相关回归](../../../../../third_party/vera20k/src/sim/combat/combat_tests/rank_and_multipliers_tests.rs)分别验证。所以不能由击杀数直接认定某一驻员升星，也不能把表中的 Elite 数值给仅有初级经验的人员。

## 行为验收

* G01 抢房按实际覆盖的油井入口、敌工程师路线、矿车通路评分。两个单位不要抢同一个最后空位。第一名到达前房屋已变主，取消后续驻防，保留侦察。
* G02 躲避仅对没有马上出门任务、状态合格的可驻者尝试。当前单位很贵时比较保留其将来的主动价值与安全收益。1 血精英有自愈条件时更应保留脱离路线。重伤房屋和无出口是反例。
* G03 反击用外部预备队响应。只有已确认本方单车堡或载具支持离开时才允许内部轮换，按卸出、重新出现、退出通道、替班进入顺序确认，任何一步失败都不重叠申请。
* G04 反驻防先判断能绕过、阻止增员、还是需要拆掉据点。对无关建筑避绕。对阻塞必经路的房屋，比较远程逼出与绕行，预留对方驻军出来后的应对。不向敌占房发 garrison。清空后要重新验证产权与红血状态。
* G05 升星只以真实反馈记录。比较混编与同质、分两房与集中、普通人与精英保留在外的三组对照，用双方损失价值、路口保持时间、实际出场率和驻军存活数检验。

## 验证

```powershell
python -B sparring/rust/ares/research/human/check_garrison.py --retail runtime/yr --rules ini/rulesmd.ini
& $sim --include-ignored occupants_are_admitted_in_order garrison_kill_pays gsi_08_05_a_mixed_garrison garrison_exit_probe_uses garrison_occupants_unlimbo garrison_retaliates_with_its_occupants
& $sim --include-ignored a_retail_tank_bunker_admits occupied_weapon_and_foundation ra2_garrison_fires passenger::allegiance_tests garrison_arrival_raises
```

[离线程序](check_garrison.py)无选项时跑三个合成测试，均已通过。加两项资源时核对原图摘要、可进驻设施计数、驻员和间隔。VERA20K 测试条件见 [CONTROL](CONTROL.md) 的 carrier-hills 目录和两项 require，两个过滤集合各 9 项实际通过。模拟层验证不等于对所有协议组合的主机实测。
