# 原版对象逐项检索与反例

覆盖 [RA Arena 四图](../../../../../docs/evaluation.md)与零售 YR 的 125 个 TechLevel 0–10 注册对象、三种展开后建造厂、八个可占领 CA 前缀建筑。未计 TechLevel=15 的 YADEPT、剧情专用对象、生成物和普通驻军民房。技术等级只是候选全集，仍需阵营、所属科技、先决条件、偷科技、地图、超武与动作检查。按阵营分支使用，不推定同一玩家可以同时生产所有内容。八个国家特色与美国空指部、尤里专属体系分别见 RequiredHouses、AMRADR 和 Y 系列条目。条件名来自原版，Alliance 指韩国，Africans 指利比亚，Confederation 指古巴，Arabs 指伊拉克。

**读法**　每行各以中文名和英文名检索一次，合计 280 次独立请求，均返回了含网址的结果。通用检索式为「红警2 尤里的复仇 中文名 技巧 战术 用法」及「Red Alert 2 Yuri revenge 英文名 strategy tactics tips CnCNet」。四图相应改用「地图 开局 抢矿 技巧 教程」与「"英文名" map strategy miners oil tips cncnet」。沙丘英文首搜 A Piece of Dune 后复查 Little Piece of Dune。对同名、误配及弱命中项另有定向检索。检索次数不代表独立攻略数，重复网页只代表同源证据。

**版本与来源**　Y 为以 YR 为使用边界，包含更改阵营或机制的对象。共为 RA2 与 YR 共有或有同类，实测只核对 YR 原版字段。图的版本、席位与差异见 [C15–18](CONTROL.md)。链接按实际命中分级。策为该对象相关的玩家攻略、战术讨论或指南段落，条为百科、科普、手册，类为同系列共用资料或上位类型，索为图名、数据、素材标识或文本目录。网页只核对了公开检索摘要或可读正文，部分站点只显示摘要。索与类都缺少针对这个具体变体的战术证据。链接和标题归各自作者，未确认转载许可，未复制原文或视频。

**条件验证**　下表末列全部为 Ares 独立提出的游戏内实验，不声称作者做过该实验或实战一定有效。先按当前对局合并后的 rulesmd.ini 检查字段，值不同则重新生成假设，不能只换价格。字段吻合也无法证明动作可发、时机合理、命中率或策略收益。建筑另用 artmd.ini 的 Foundation、实际占格、地形与本帧 place。技能另追踪下游配置段、对象状态、合法候选及实际反馈。地图须核对原图摘要和出生点。研究不导入其他陪练数据。

运行 `python -B sparring/rust/ares/research/human/check_objects.py --rules ini/rulesmd.ini` 核对台账和基准字段，省略 --rules 时只做静态检查。工具不联网、不解析地图、不模拟覆盖或 INI 继承，不下载网页。变体文件比较仅提示失配，后续仍须读取本局实际生效配置。

|ID|中文 / English|版|来源|基准条件|实验与撤销条件|
|---|---|---|---|---|---|
|PCOFDUNE|沙丘一角 / Little Piece of Dune|图|[索](https://www.bilibili.com/video/BV1EvztB6E4s/)|见 C15|比较首工程师奔井、先占机场、家矿三开局，记录占点后首次可建帧。对方先占使首奖假设失效|
|XHAILMARY|万福玛利亚 / Hail Mary|图|[索](https://www.cnclabs.com/downloads/details/846/)|见 C16|把十二口井按到达时间分组，比较双线与护送同路。首位工程师损失或无现金时停止扩招|
|TOUROFEGYPT|埃及之旅 / Tour of Egypt|图|[策](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/)|见 C17|比较高地前置与贴矿后扩，测单挑返回主矿所需时间。多人侧翼无人补位时撤回|
|XMP32S8|冰天雪地 宝石冰天 / Heck Freezes Over|图|[策](https://m.duote.com/tech/6/17997.html)|见 C18|按 0/6 席比较先取宝石与防近矿。首轮侧袭使卸矿次数下降时压缩战线|
|CAOILD|油井 / Tech Oil Derrick|共|[条](https://cnc-central.fandom.com/wiki/Tech_Oil_Derrick_%28Red_Alert_2%29)|ProduceCashAmount=20|确认首次中立占领后再向外枚举建筑，记录起始金与第一处合法落点。转手无首奖|
|CAAIRP|科技机场 / Tech Airport|共|[策](https://m.uc129.com/zhanshu/yuri/5080_2.html)|SuperWeapon=ParaDropSpecial|等占领反馈后检查可用空降，首选未覆盖矿区侧后。无新增动作则只计建造支点|
|SMIN|奴隶矿车 / Slave Miner|Y|[条](https://cnc.fandom.com/wiki/Slave_miner)|SlavesNumber=5|按剩余矿量决定收起、短移、再展开。比较停采到下一笔回款，奴隶未跟上时留原地|
|CMIN|超时空采矿车 / Chrono Miner|共|[条](https://ramboplay.com/post/1214017053916491776)|Teleporter=yes|比较满载自动回矿与生产断资前手动回矿。若下次出矿延误大于解锁收益则保持自动|
|HARV|武装采矿车 / War Miner|共|[类](https://m.uc129.com/zhanshu/yuri/18302_2.html)|Storage=40|护矿和采矿分开计时，缩短离开矿区追逐的距离。丢一轮卸矿而未救下单位时撤回|
|GAREFN|盟军 矿厂 / Allied Ore Refinery|共|[条](https://cnc-central.fandom.com/wiki/Allied_ore_refinery_%28Red_Alert_2%29)|FreeUnit=CMIN|放置前比较贴宝石与留第二辆车回矿入口，测首两次回款。排队抵消距离收益则换位|
|NAREFN|苏军 矿厂 / Soviet Ore Refinery|共|[条](https://cnc-central.fandom.com/wiki/Soviet_ore_refinery_%28Red_Alert_2%29)|FreeUnit=HARV|用赠车到账前后的往返时间判定第二矿厂时点。矿脉将尽时改造车或暂存现金|
|YAREFN|奴隶矿场 展开 / Slave Miner deployment|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-slave-miner-economy-guide)|BaseNormal=no|只将展开点列为采集终端，对比离下一矿簇远近。缺少再展开候选时禁止收起|
|AMCV|盟军 基地车 / Allied MCV|共|[类](https://cnc-central.fandom.com/wiki/Mobile_construction_vehicle_%28Red_Alert_2%29)|DeploysInto=GACNST|保留 4×4 展开面和第一座电厂外环，比较原地与短移。首矿入账延后则停止搬迁|
|SMCV|苏联 基地车 / Soviet MCV|共|[类](https://cnc-central.fandom.com/wiki/Mobile_construction_vehicle_%28Red_Alert_2%29)|DeploysInto=NACNST|用 3×2 电厂方向倒推 4×4 展开位，比较多走一段与少造中继。禁止重部署时仅初开适用|
|PCV|尤里 基地车 / Yuri MCV|Y|[类](https://cnc-central.fandom.com/wiki/Mobile_construction_vehicle_%28Red_Alert_2%29)|DeploysInto=YACNST|先预演电厂及兵营再展开，不把移动矿场当下一跳。无合法建造面时保留替代点|
|ENGINEER|盟军 工程师 / Allied Engineer|共|[类](https://cnc.fandom.com/wiki/Engineer_%28Red_Alert_2%29)|Engineer=yes|比较步行抢井与 IFV 运送，记录进入确认帧。装卸额外耗时抹平到达优势即取消|
|SENGINEER|苏军 工程师 / Soviet Engineer|共|[类](https://cnc.fandom.com/wiki/Engineer_%28Red_Alert_2%29)|Engineer=yes|比较履带车护送抢井和留家抢修，按避免损失与占井实付决策。桥屋不能作为修复任务|
|YENGINEER|尤里 工程师 / Yuri Engineer|Y|[类](https://cnc.fandom.com/wiki/Engineer_%28Red_Alert_2%29)|Engineer=yes|比较步行占机场与先占井建支点。未确认己方所有权前不分配后续空降|
|SPY|间谍 / Spy|共|[条](https://ramboplay.com/post/1209612897652633600)|Infiltrate=yes|侦察后在对手回矿与消费之间尝试进入矿厂，实测己方入账。缺少渗透候选或库存低则延迟|
|DRON|恐怖机器人 蜘蛛 / Terror Drone|共|[策](https://ra2.com/information/1240070237655822336)|Speed=10|首只蜘蛛分配独立绕路而非跟主群，观察维修点与目标停留窗口。接触前被拦则改线|
|HTNK|犀牛坦克 / Rhino Tank|共|[条](https://cnc.fandom.com/wiki/Rhino_tank_%28Red_Alert_2%29)|Speed=6|接战前按可用宽度展开前排，第一轮后拉出低血车。侧翼过长减少同时攻击数则收窄|
|MTNK|灰熊坦克 / Grizzly Tank|共|[条](https://cnc-central.fandom.com/wiki/Grizzly_battle_tank)|Speed=7|用更短的接敌线试探空侧，比较边移边打和回撤重整的剩余价值。落后车辆掉队则等待|
|LTNK|狂风坦克 / Lasher Tank|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-lasher-tank-lane-choice-guide)|Speed=7|保留一组在磁电单位前侧，另一组检查侧线。若拆分后不能阻止近身则合流|
|TELE|磁电坦克 / Magnetron|Y|[策](https://www.hongjing.cc/yr-magnetron-352.html)|Primary=MagneticBeam|对候选比较牵引落点和最近目标，逐帧看实际位移与同伴可接续性。无有效落点时退出|
|YURI|尤里复制人 / Yuri Clone|Y|[条](https://bkso.baidu.com/item/%E5%B0%A4%E9%87%8C%E5%A4%8D%E5%88%B6%E4%BA%BA/9552264?fromModule=lemma_inlink)|Primary=MindControl|只在可控目标接近时前移，控制后比较保留与回收可兑现价值。控制者危险时及时撤回|
|YURIPR|尤里X / Yuri Prime|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-yuri-prime-infiltration-guide.html)|BuildLimit=1|优先有连续收益的可控建筑，比较短时控制和保持原阵地。目标无合法候选就换线|
|FV|多功能步兵车 / IFV|共|[策](https://www.ra2.com/information/1214387759885803520)|Gunner=yes|按可用乘员切换抢点、维修或空防，记录装卸损失。附近空袭时预留空车|
|HTK|防空履带车 / Flak Track|共|[条](https://www.gamersky.com/handbook/200803/99737.shtml)|Passengers=5|先探卸载格再送工程师，比较分批与同车运输。卸载面受堵时撤回|
|BFRT|战斗要塞 / Battle Fortress|Y|[策](https://forums.cncnet.org/topic/10070-how-to-counter-battle-fortress-with-guardians-sealsniper/)|OpenTopped=yes|改变乘员组合比较移动保护与远程输出，测全车加乘员损失。无撤退路时不压入|
|MIND|精神控制车 / Mastermind|Y|[条](https://ra2.com/information/1226282128176914432)|Primary=MultipleMindControlTank|接近前估计即将新增控制数量，超负荷前移出接触区。观测到持续掉血就止损|
|E1|美国大兵 / GI|共|[策](https://ra2.com/information/1204553155679948800)|DeployFire=yes|小组交替展开和移动，比较首轮覆盖与未展开时暴露。车辆即将碾过时不锁在原地|
|E2|动员兵 / Conscript|共|[条](https://cnc-central.fandom.com/wiki/Conscript_%28Red_Alert_2%29)|Occupier=yes|比较先占中立房屋与分散探油，统计封路时间。目标不可驻军或窗口已过则转侦察|
|SHK|磁爆步兵 / Tesla Trooper|共|[条](https://cnc.fandom.com/wiki/Tesla_trooper_%28Red_Alert_2%29)|Primary=ElectricBolt|比较留在磁暴线圈旁和外出护送，按缺电窗口内实际响应验证。线圈不存在时释放队员|
|JUMPJET|火箭飞行兵 / Rocketeer|共|[条](https://ra2.com/information/1076618825851883520)|JumpjetSpeed=30|绕开已有空防探后矿，比较保持视野与进入攻击范围。矿区空置或拦截出现时退回|
|GHOST|海豹部队 / Navy SEAL|共|[条](https://cnc-central.fandom.com/wiki/Navy_SEAL_%28Red_Alert_2%29)|C4=yes|检查可登陆岸线与可进入目标，比较沿水域和乘车。上岸点无路或行动不可用时取消|
|IVAN|疯狂伊文 / Crazy Ivan|共|[策](https://forums.cncnet.org/topic/4278-crazy-ivan/)|Ivan=yes|标记已附加效果的目标并退出重复派单，观察真实生效时间。状态已消失时重新估值|
|DESO|辐射工兵 / Desolator|共|[条](https://ra2.com/information/1076617671453593600)|DeployFire=yes|在己方采矿路径之外测试短时展开与收起，测双方通行损失。污染代价超过拦截收益时停止|
|DOG|苏军 狗 / Soviet Attack Dog|共|[类](https://cnc.fandom.com/wiki/Attack_dog_%28Red_Alert_2%29)|DetectDisguise=yes|苏军狗先查抢井路线另一分岔，与工程师保持回援距离。对方纯车开局时退到基地|
|CLEG|超时空军团兵 / Chrono Legionnaire|共|[策](https://post.smzdm.com/p/apq20o62/)|Teleporter=yes|用分段跳跃比较长跳后的恢复时间，记录首次有效行动帧。目标离场则立刻重选|
|CCOMAND|超时空突击队 / Chrono Commando|共|[条](https://bkso.baidu.com/item/%E8%B6%85%E6%97%B6%E7%A9%BA%E7%AA%81%E5%87%BB%E9%98%9F/0?fromModule=lemma_inlink)|RequiresStolenAlliedTech=yes|先确认偷科技后真实生产候选，比较分段传送和直达。若恢复前丢失目标则放弃|
|PTROOP|心灵突击队 / Psi Commando|共|[条](https://ra2.com/information/1076619670479851520)|RequiresStolenThirdTech=yes|比较临时控制挡路车辆与靠近建筑的机会成本。隐藏单位未解锁时禁止预订生产|
|CIVAN|超时空伊文 / Chrono Ivan|共|[条](https://bkso.baidu.com/item/%E8%B6%85%E6%97%B6%E7%A9%BA%E4%BC%8A%E6%96%87/0?fromModule=lemma_inlink)|RequiresStolenSovietTech=yes|解锁后比较短跳和长跳的可操作窗口。若跨跳后目标消失则取消后续动作|
|SNIPE|狙击手 / Sniper|共|[条](https://cnc-central.fandom.com/wiki/Sniper_%28Red_Alert_2%29)|RequiredHouses=British|比较步行和乘 IFV 拦截工程师，预留卸载路。目标全为车辆时取消专属投入|
|TANY|谭雅 / Tanya|共|[条](https://bkso.baidu.com/item/%E8%B0%AD%E9%9B%85%C2%B7%E4%BA%9A%E5%BD%93%E6%96%AF/9339866?fromModule=lemma_inlink)|C4=yes|比较水路与陆路进入，退出路线先验可达。目标不合法或无返程窗口时不进入|
|FLAKT|防空步兵 / Flak Trooper|共|[条](https://ra2.com/information/1076617025199427584)|Secondary=FlakGuyAAGun|比较跟矿车与分驻两端拦截飞行兵，按存活车辆和覆盖空窗验证。地面压力高时收回|
|TERROR|恐怖分子 / Terrorist|共|[策](https://m.uc129.com/zhanshu/yuri/18303_2.html)|RequiredHouses=Confederation|比较搭车分线与同队步行，按整车及乘员总价计结果。卸载点不再合法时放弃|
|ADOG|盟军 狗 / Allied Attack Dog|共|[类](https://cnc.fandom.com/wiki/Attack_dog_%28Red_Alert_2%29)|DetectDisguise=yes|盟军狗保留一只守高价值入口，另一只探路。没有渗透机会时释放守卫名额|
|GGI|重装大兵 / Guardian GI|Y|[条](https://gamepedia.cursecdn.com/cnc_gamepedia_en/8/8e/Red_Alert_2_-_Yuri%27s_Revenge_-_English.pdf#page=16)|DeployFire=yes|按车辆到达窗口提前展开，比较车内驻守和地面展开。需要快速改道就先收起|
|INIT|尤里新兵 / Initiate|Y|[条](https://cnc.fandom.com/wiki/Initiate_%28Yuri%27s_Revenge%29)|Occupier=yes|比较驻守矿道建筑与分散跟进，按有效覆盖帧计。建筑失守风险高时提前撤出|
|BORIS|鲍里斯 / Boris|Y|[条](https://www.bilibili.com/opus/867390287784181761)|AirstrikeTeam=2|锁定持续可见建筑并计算等待期间失去的机动性。支援中断则回安全点再试|
|BRUTE|狂兽人 / Brute|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-brute-charge-threats-guide)|Speed=6|用掩护接近车辆，保留一组作矿口阻挡。步兵压制导致到达率低则取消近身|
|VIRUS|病毒狙击手 / Virus|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-virus-initiate-infantry-roles-guide)|Primary=Virusgun|按步兵分布选目标，检查效果是否波及己方。己方密集或对方机械化则后移|
|YDOG|尤里 苏军警犬 / Yuri Soviet Attack Dog|Y|[索](https://hj.quanzhan.co/units/yr-yuri-attack-dog/)|RequiredHouses=YuriCountry|仅在尤里取得苏军兵营且出现对应候选时测试看守矿口。缺任一条件就排除|
|YADOG|尤里 盟军警犬 / Yuri Allied Attack Dog|Y|[索](https://hj.quanzhan.co/units/yr-yuri-allied-attack-dog/)|RequiredHouses=YuriCountry|仅在尤里取得盟军兵营并能生产时测试侦察侧翼。未解锁不把普通犬视为此变体|
|APOC|天启坦克 / Apocalypse Tank|共|[条](https://cnc-central.fandom.com/wiki/Apocalypse_tank_%28Red_Alert_2%29)|Speed=4|以慢车为时间基准同步快车接战，和快车先到比较。对方持续后撤则拆队|
|SAPC|苏军 两栖运输船 / Soviet Amphibious Transport|共|[类](https://cnc-central.fandom.com/wiki/Amphibious_transport_%28Red_Alert_2%29)|Passengers=12|苏军载具先探可返航岸格，再派第二批。第一批未能卸载时停止追加|
|CARRIER|航空母舰 / Aircraft Carrier|共|[条](https://cnc.fandom.com/wiki/Aircraft_carrier_%28Red_Alert_2%29)|Primary=HornetLauncher|在护航范围内比较留位与调整航位，按舰载机返航后的再出动计。回航期遇威胁则转移|
|V3|V3火箭车 / V3 Launcher|共|[条](https://cnc-central.fandom.com/wiki/V3_rocket_launcher)|Primary=V3Launcher|比较持续瞄同一建筑与更换空闲目标，按实际命中兑现。对方稳定拦截时停止增产|
|ZEP|基洛夫空艇 / Kirov Airship|共|[条](https://cnc-central.fandom.com/wiki/Kirov_Airship_%28Red_Alert_2%29)|Speed=5|远线移动时同步近线试探，统计对手转防与己方时间成本。对方不转防且航程过长则取消追加|
|DEST|驱逐舰 / Destroyer|共|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-naval-boomer-sea-control-guide)|Primary=155mm|和海豚错位搜索，按发现潜航目标后实际响应帧验证。无可探索水路时退出|
|SUB|台风级潜艇 / Typhoon Attack Sub|共|[条](https://cnc.fandom.com/wiki/Typhoon_attack_submarine)|SensorsSight=7|比较潜航盯运输与跟主力，观测暴露后退路。反潜覆盖连片时撤出|
|AEGIS|神盾巡洋舰 / Aegis Cruiser|共|[策](https://m.uc129.com/zhanshu/yuri/18303_2.html)|Primary=Medusa|靠近舰群留出机动水面，比较跟随单舰与守返航线。空中威胁不出现则停造|
|LCRF|盟军 两栖运输船 / Allied Amphibious Transport|共|[类](https://cnc-central.fandom.com/wiki/Amphibious_transport_%28Red_Alert_2%29)|Passengers=12|按装载价值拆成两次渡运，先查上岸后去矿区的路。第一批无法通过时换岸|
|DRED|无畏级战舰 / Dreadnought|共|[条](https://cnc-central.fandom.com/wiki/Dreadnought_%28Red_Alert_2%29)|Primary=DredLauncher|等护航确认后选择沿岸可见目标，按实到效果与被拦截次数估值。水面失守立即撤出|
|SHAD|夜鹰直升机 / Nighthawk Transport|共|[条](https://www.bilibili.com/opus/383515264997202832)|Passengers=5|先保留备用降落格再运步兵抢点，比较同路地面方案。降落格丢失就改航|
|SQD|巨型乌贼 / Giant Squid|共|[条](https://bkso.baidu.com/item/%E5%B7%A8%E5%9E%8B%E4%B9%8C%E8%B4%BC/13005774?fromModule=lemma_inlink)|Primary=SquidGrab|对孤立舰船和受海豚掩护舰船分别观察持续束缚时间。被迅速解救时转移|
|DLPH|海豚 / Dolphin|共|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-naval-boomer-sea-control-guide)|SensorsSight=8|留一只在高价值舰船附近，比较救援时间和外出探潜收益。无水面目标时释放|
|TNKD|坦克杀手 / Tank Destroyer|共|[条](https://bkso.baidu.com/item/%E5%9D%A6%E5%85%8B%E6%9D%80%E6%89%8B/13985014?fromModule=lemma_inlink)|RequiredHouses=Germans|对方车辆成群时用普通车保护侧面，比较换成等价灰熊的结果。步兵主导时停止增产|
|TTNK|磁能坦克 / Tesla Tank|共|[策](https://www.uc129.com/zhanshu/yuri/5436.html)|RequiredHouses=Russians|比较随主力与侧线短接触，按实际接敌帧与存活价值检验。到达前持续失血时回撤|
|SREF|光棱坦克 / Prism Tank|共|[策](https://ra.games98.com/36626.html)|Speed=4|后排留车距和退路，比较集中打建筑与清理接近单位。被快速近身时提前重整|
|HYD|海蝎 / Sea Scorpion|共|[条](https://cnc.fandom.com/wiki/Sea_Scorpion)|Speed=8|跟慢舰保护转弯区，比较固定巡逻和跟队。航道过窄引发堵塞就分开|
|MGTK|幻影坦克 / Mirage Tank|共|[条](https://www.bilibili.com/opus/903009177442451488)|DisguiseWhenStill=yes|在敌方预计必经格附近停留，比较静止等待和持续前进。对方改道后重新布局|
|DTRUCK|自爆卡车 / Demolition Truck|共|[条](https://cnc.fandom.com/wiki/Demolition_truck_%28Red_Alert_2%29)|RequiredHouses=Africans|按对方转防成本与整车损失比较真假分线。没有可兑现的第二线压力时不派|
|YHVR|尤里 气垫船 / Yuri Hover Transport|Y|[索](https://www.rtsmuseum.com/ra2/en/units/YHVR)|Passengers=12|探出岸线后运尤里步兵到侧翼，对照主线行走。卸载区受控则保留船上撤回|
|YTNK|盖特机炮坦克 / Gattling Tank|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-gattling-target-priority-guide)|RateDown=50|尽可能延续有效接触，比较追逐新目标与保持当前目标。脱离后重新观察升速状态|
|CAOS|神经突击车 / Chaos Drone|Y|[条](https://ra2.com/information/1076629460002164736)|Primary=ChaosAttack|选择敌方密集且远离己方的局面测试状态效果。波及己方收益转负时取消|
|BSUB|雷鸣潜艇 / Boomer|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-naval-boomer-sea-control-guide)|Primary=BoomerTorpedo|先确认对方反潜空隙，再比较水下机动和停留施压。暴露后无退路则不前移|
|SCHP|武装直升机 / Siege Chopper|Y|[条](https://ra2.com/information/1076626323409358848)|IsSimpleDeployer=yes|比较提前落地部署与飞行伴随，计入收放时间。对方转向时尽早收起|
|DISK|镭射幽浮 / Floating Disc|Y|[条](https://ra2.com/information/1076629815347793920)|Primary=DiskLaser|比较压制供电和转移矿厂收入，要求效果被确认。对方空防覆盖或停留不够则撤离|
|ROBO|遥控坦克 / Robot Tank|Y|[策](https://www.hongjing.cc/yr-britain-vs-294.html)|PoweredUnit=yes|核对控制中心供电后走普通车不可达路线，保留断电恢复分支。供电不稳时不远派|
|ORCA|入侵者战机 / Harrier|共|[策](https://www.hj2.cn/forums/topic/11-12)|Dock=GAAIRC,AMRADR|按返航补给周期分批出动，比较同目标过量与分配多个目标。无空闲停机位则停产|
|BEAG|黑鹰战机 / Black Eagle|共|[条](https://wapbaike.baidu.com/item/%E9%BB%91%E9%B9%B0%E6%88%98%E6%9C%BA/4165468)|RequiredHouses=Alliance|韩国按目标剩余价值分配先后波次，记录返航后再出动时间。跟进前目标消失就取消|
|GAPOWR|盟军 发电厂 / Allied Power Plant|共|[条](https://cnc-central.fandom.com/wiki/Power_plant_%28Red_Alert_2%29)|Adjacent=2|以 2×2 电厂靠矿角和居中放置作对照，测第一座矿厂可建帧。无下一跳时改方向|
|GAPILE|盟军 兵营 / Allied Barracks|共|[条](https://cnc-central.fandom.com/wiki/Allied_barracks_%28Red_Alert_2%29)|Factory=InfantryType|用 3×2 横向边提前放出工程师，核对出生格到井距离。矿车出口受堵时偏置|
|GADEPT|盟军 维修厂 / Allied Service Depot|共|[类](https://gl.ali213.net/html/2020-8/471623.html)|UnitRepair=yes|把待修车按能否自行到达、返场时间排队。排队期间可直接补车时取消远程返修|
|GATECH|盟军 作战实验室 / Allied Battle Lab|共|[策](https://www.9game.cn/hj2yldfc/9546546.html)|Prerequisite=GAWEAP,RADAR,GACNST|先锁定下一项可负担的高级生产再升科技，记录解锁后空转时间。供电边缘时延后|
|GAWEAP|盟军 重工 / Allied War Factory|共|[条](https://cnc-central.fandom.com/wiki/Allied_war_factory_%28Red_Alert_2%29)|Factory=UnitType|用 5×3 长边延伸同时保留首车转弯格，比较生产口朝向矿与战线。堵塞就调整|
|NAPOWR|磁能反应炉 / Tesla Reactor|共|[条](https://cnc-central.fandom.com/wiki/Tesla_reactor)|Power=150|以 3×2 的长边靠近目标矿，和先居中保电比较。斜向地形阻止下一跳时改位|
|NATECH|苏军 作战实验室 / Soviet Battle Lab|共|[条](https://cnc-central.fandom.com/wiki/Soviet_battle_lab_%28Red_Alert_2%29)|Prerequisite=NAWEAP,RADAR,NACNST|把实验室时点与后续工业工厂所需余款联算，比较首笔折价帧。队列空闲时延后|
|NAHAND|苏军 兵营 / Soviet Barracks|共|[条](https://cnc-central.fandom.com/wiki/Soviet_barracks_%28Red_Alert_2%29)|Factory=InfantryType|用 2×2 兵营补末端缺口，尽量让工程师在抢井一侧出生。无井时比较防守位置|
|GAWALL|盟军 围墙 / Allied Wall|共|[类](https://cnc-central.fandom.com/wiki/Fortress_Walls_%28Red_Alert_2%29)|Wall=yes|围住受渗透面时保留己方出口，测工程师到达路径变化。妨碍卸矿则撤销该布局|
|NARADR|苏军 雷达 / Soviet Radar Tower|共|[条](https://gamepedia.cursecdn.com/cnc_gamepedia_en/b/b5/Red_Alert_2_-_English.pdf#page=24)|Radar=yes|比较先出雷达解锁下一建筑和继续补车，记录首个有效科技动作。不能把雷达当全图实时视野|
|NAWEAP|苏军 重工 / Soviet War Factory|共|[条](https://cnc-central.fandom.com/wiki/Soviet_war_factory_%28Red_Alert_2%29)|Factory=UnitType|对比前置和后置首车到达时间，预留第二辆车出厂格。受堵时间高于路程节约就换位|
|NAWALL|苏军 围墙 / Soviet Wall|共|[类](https://cnc-central.fandom.com/wiki/Fortress_Walls_%28Red_Alert_2%29)|Wall=yes|只补限制入口的墙段，验证是否仍能让履带车驶出。若对手绕行几乎无损则停造|
|NAPSIS|心灵感应器 / Psychic Radar|Y|[条](https://ra2.com/information/1076677182688940032)|PsychicDetectionRadius=15|对照有无感应器时观测包里能识别的信息与科技候选。没有暴露额外信息时不预判敌人命令|
|NALASR|哨戒炮 / Sentry Gun|共|[策](https://www.3dmgame.com/gl/3954121.html)|Adjacent=4|利用较大放置范围临时补守近矿，统计拖延到援军到达的时间。禁止拿它续建下一跳|
|NASAM|爱国者飞弹 / Patriot Missile|共|[条](https://cnc-central.fandom.com/wiki/Patriot_missile_system_%28Red_Alert_2%29)|Powered=yes|比较保护矿厂与空指部的重合区域，测实际拦截机会。若断电使其失效先补电|
|GAYARD|盟军 船厂 / Allied Naval Shipyard|共|[策](https://gamefaqs.gamespot.com/pc/476890-command-and-conquer-red-alert-2-yuris-revenge/faqs/9899)|Naval=yes|先确认水面连通到目标岸格，再定船厂位置。小型封闭湖面没有可兑现目标时不投产|
|NAIRON|铁幕装置 / Iron Curtain|共|[条](https://cnc.fandom.com/wiki/Iron_Curtain_%28Red_Alert_2%29)|SuperWeapon=IronCurtainSpecial|充能后保留同一时刻可覆盖的队员，比较等待集结与立即使用。无合法候选不计收益|
|NADEPT|苏军 维修厂 / Soviet Service Depot|共|[类](https://gl.ali213.net/html/2020-8/471623.html)|UnitRepair=yes|返修路径优先避开重工出口，比较高等级车辆与新车排队顺序。无法到达则转移|
|GACSPH|超时空转换器 / Chronosphere|共|[条](https://cnc-central.fandom.com/wiki/Chronosphere_%28Red_Alert_2%29)|SuperWeapon=ChronoSphereSpecial|保留目标区可落脚格并观察传送后存活，比较同线集中与跨线支援。可用空间不足则换区|
|GAWEAT|天气控制器 / Weather Control Device|共|[条](https://cnc-central.fandom.com/wiki/Weather_control_device_%28Red_Alert_2%29)|SuperWeapon=LightningStormSpecial|比较保留冷却与在高价值建筑聚集区使用，逐项确认效果。目标已搬迁时重选|
|TESLA|磁暴线圈 / Tesla Coil|共|[策](https://m.uc129.com/zhanshu/yuri/27467.html)|Powered=yes|比较缺电前后邻近磁暴步兵支援与单建第二座，观察实际响应。步兵有更高价值任务则取消|
|NAMISL|核弹发射井 / Nuclear Missile Silo|共|[条](https://www.bilibili.com/opus/351216110207525246/)|SuperWeapon=NukeSpecial|检查本局超武开关和充能进展，比较即时使用与等待对方聚集。若掉电或丢失候选则暂停|
|ATESLA|光棱塔 / Prism Tower|共|[条](https://cnc-central.fandom.com/wiki/Prism_tower_%28Red_Alert_2%29)|Overpowerable=false|比较可相互支援的布局和分散矿区布局，实际记录联动次数。若从未联动则不用额外计分|
|NAYARD|苏军 船厂 / Soviet Naval Shipyard|共|[条](https://cnc-central.fandom.com/wiki/Soviet_naval_shipyard_%28Red_Alert_2%29)|Naval=yes|先证实船厂出口和海路可用，按目标航程比较近岸和外海落点。无水面通路就不建|
|GASPYSAT|间谍卫星 / Spy Satellite Uplink|共|[条](https://cnc-central.fandom.com/wiki/Spy_satellite_%28Red_Alert_2%29)|SpySat=yes|卫星上线后比较新鲜可见目标数与常规侦察。地形已知而实体未暴露时保留观察员|
|GAGAP|裂缝产生器 / Gap Generator|共|[条](https://cnc.fandom.com/wiki/Gap_generator_%28Red_Alert_2%29)|GapGenerator=yes|比较重点设施被覆盖前后的敌方观察结果，需双席对照。对方已驻近距离观察单位时不假定隐身|
|GTGCAN|巨炮 / Grand Cannon|共|[策](https://www.juduo.cc/club/2577249.html)|RequiredHouses=French|法国比较从己方油井向前放置和主矿防守，记录实际覆盖与耗电。无支点或供电不足则改位|
|NANRCT|核子反应炉 / Nuclear Reactor|共|[条](https://cnc-central.fandom.com/wiki/Nuclear_reactor_%28Red_Alert_2%29)|Power=2000|比较集中供电和分散供电，按单点失去后仍可运行的队列计。负荷很低时推迟高级供电|
|GAPILL|机枪碉堡 / Pillbox|共|[条](https://cnc-central.fandom.com/wiki/Pillbox_%28Red_Alert_2%29)|BaseNormal=no|比较临时守住矿口与紧贴兵营，记录救回矿车次数。免电建筑仍需本步合法位置|
|NAFLAK|防空炮 / Flak Cannon|共|[条](https://cnc-central.fandom.com/wiki/Flak_cannon_%28Red_Alert_2%29)|Powered=yes|按对手重复飞行航线移动候选落点，比较覆盖两矿区的效果。长时间无空中目标时取消后续|
|NACLON|复制中心 / Cloning Vats|Y|[条](https://ra2.com/information/1076673229812551680)|Cloning=yes|先核对阵营和版本再增加步兵产量，逐次确认复制单位出现。出口堵塞或无复制时停止计值|
|GAOREP|矿石精炼器 / Ore Purifier|共|[策](https://www.uc129.com/zhanshu/yuri/8472.html)|OrePurifier=yes|按未来实际卸矿收入计算回本时间，比较继续投矿车。矿脉枯竭或低电时推迟|
|GAAIRC|空指部 / Airforce Command Headquarters|共|[条](https://gamepedia.cursecdn.com/cnc_gamepedia_en/9/94/Command_%26_Conquer_-_Red_Alert_2.pdf#page=46)|NumberOfDocks=4|预留飞机返航停机位，比较补第二座与等待空位的再出动次数。未满载时暂缓|
|AMRADR|美国 空指部 / American Airforce Command|共|[类](https://gamefaqs.gamespot.com/pc/476890-command-and-conquer-red-alert-2-yuris-revenge/faqs/31699)|SuperWeapon=AmericanParaDropSpecial|美国分别记录空降出现时点及机场独立收益。若只有一个可用候选则不重复规划空降|
|YAPOWR|生化反应炉 / Bio Reactor|Y|[条](https://cnc-central.fandom.com/wiki/Bio_reactor)|Power=150|比较放入闲置步兵与另建电厂的供电收益，保留最低防守人数。缺少入驻动作时删除该分支|
|YABRCK|尤里 兵营 / Yuri Barracks|Y|[条](https://cncnz.com/games/yuris-revenge/yuris-structures/)|Factory=InfantryType|用 2×3 纵向展开连到下一座建筑，保留新兵进入建筑的路。横向不足时改用电厂方向|
|YAWEAP|尤里 战车工厂 / Yuri War Factory|Y|[类](https://gamepedia.cursecdn.com/cnc_gamepedia_en/8/8e/Red_Alert_2_-_Yuri%27s_Revenge_-_English.pdf#page=22)|Factory=UnitType|预留移动矿场和战车不同出口，比较第一批车辆脱离基地时间。两路共用狭口时错峰|
|YAYARD|尤里 潜艇船坞 / Submarine Pen|Y|[类](https://gamepedia.cursecdn.com/cnc_gamepedia_en/8/8e/Red_Alert_2_-_Yuri%27s_Revenge_-_English.pdf#page=22)|Naval=yes|核实连通水域和下一生产项后建造，比较运输与潜航线路。无合法水面落点时退出|
|YATECH|尤里 作战实验室 / Yuri Battle Lab|Y|[类](https://gamepedia.cursecdn.com/cnc_gamepedia_en/8/8e/Red_Alert_2_-_Yuri%27s_Revenge_-_English.pdf#page=23)|Prerequisite=YAWEAP,YACNST,RADAR|比较先解锁高级控制与继续补充现有部队，记录首次有效控制时点。对手免控为主则改线|
|GAFWLL|尤里 城墙 / Citadel Wall|Y|[条](https://cnc-central.fandom.com/wiki/Fortress_Walls_%28Red_Alert_2%29)|Wall=yes|在回收厂和生化炉入口外比较短墙导流与完全开放。阻碍被控车辆回收则取消|
|YAGGUN|盖特机炮 / Gattling Cannon|Y|[条](https://cnc.fandom.com/wiki/Gattling_cannon_%28Yuri%27s_Revenge%29)|RateDown=50|比较集中保护供电和前置护矿，统计持续接触时间。离开有效范围后不沿用前轮效果|
|YAPSYT|心灵控制塔 / Psychic Tower|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-psychic-tower-defense-guide)|Power=-100|核对当前控制容量再引导敌方接近，留意供电损失后归属。已满或目标免控时撤回|
|NAINDP|工业工厂 / Industrial Plant|Y|[策](https://www.uc129.com/zhanshu/yuri/8472.html)|FactoryPlant=yes|统计后续实际折价订单总额，比较提前建造与等额扩军。订单太少无法回本时推迟|
|YAGRND|部队回收厂 / Grinder|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-grinder-recycle-timing-guide)|Grinding=yes|把临时控制的高价值车辆送回并核对到账，和继续作战比较。路程超过控制窗口时取消|
|YAGNTC|基因突变器 / Genetic Mutator|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-dual-superweapon-timing-guide)|SuperWeapon=GeneticConverterSpecial|按可转化步兵数量比较留待下一波与立即使用。若附近没有安全回收路径则分开计算后续收益|
|YAPPET|心灵控制器 / Psychic Dominator|Y|[策](https://oglink.cn/play/red-alert-2-yuris-revenge-dual-superweapon-timing-guide)|SuperWeapon=PsychicDominatorSpecial|记录实际转移所有权及存活时间，和保留冷却相比。目标散开或不符合资格时换区|
|NATBNK|坦克碉堡 / Tank Bunker|Y|[条](https://ra2.com/information/1076674679956131840)|Bunker=yes|比较一辆合格车入堡与自由机动，统计该区域有效驻守时间。对方改道就释放车辆|
|GAROBO|遥控中心 / Robot Control Center|Y|[条](https://cncnz.com/games/yuris-revenge/new-allied-structures/)|Power=-100|断电前让可控车辆优先回到陆地，观察恢复供电后的可用数量。缺少安全陆路时不远渡|
|NABNKR|战斗碉堡 / Battle Bunker|Y|[条](https://bkso.baidu.com/item/%E6%88%98%E6%96%97%E7%A2%89%E5%A0%A1/0?fromModule=lemma_inlink)|MaxNumberOccupants=5|先估算步兵赶到时间再前置，比较空堡与及时驻军的守矿效果。无人能到则取消前置|
|GACNST|盟军 建造厂 / Allied Construction Yard|共|[条](https://cnc-central.fandom.com/wiki/Allied_construction_yard_%28Red_Alert_2%29)|UndeploysInto=AMCV|收起前检查首矿和重工建造状态，比较留下支点与转场。移动后不能展开时回备用点|
|NACNST|苏联 建造厂 / Soviet Construction Yard|共|[条](https://cnc-central.fandom.com/wiki/Soviet_construction_yard_%28Red_Alert_2%29)|UndeploysInto=SMCV|保留供电和战车生产的替代方案，比较基地车前移与另造一辆。未开启重部署时只保留后者|
|YACNST|尤里 建造厂 / Yuri Construction Yard|Y|[类](https://cncnz.com/games/yuris-revenge/yuris-units/)|UndeploysInto=PCV|单独记录主基地和移动矿场的可建范围，比较搬家后第一次有效放置。矿场无法替代建造厂|
|CAHOSP|旧市民医院 / Old Civilian Hospital|共|[索](https://github.com/eppoha/Red_Alert_Yuri-s_Revenge/blob/main/artmd.ini)|InfantryGainSelfHeal=1|旧医院占领前后对照同伤势步兵的恢复量。未观测到持续回复时不沿用新版医院估值|
|CAMACH|科技机器商店 / Tech Machine Shop|Y|[条](https://cnc-central.fandom.com/wiki/Tech_Machine_Shop)|UnitsGainSelfHeal=1|比较远程受损车辆在占领前后的恢复速度，排除已有等级自愈。仅有满血车辆时降低优先级|
|CAOUTP|科技前哨站 / Tech Outpost|共|[条](https://bkso.baidu.com/item/%E7%A7%91%E6%8A%80%E5%89%8D%E5%93%A8%E7%AB%99/5259290?fromModule=lemma_inlink)|UnitRepair=yes|优先测试矿车能否合法进入前哨站维修，比较返基地路程。无法绑定修复动作时只确认实际效果|
|CATHOSP|科技医院 / Tech Hospital|共|[条](https://cnc-central.fandom.com/wiki/Tech_Hospital_%28Red_Alert_2%29)|InfantryGainSelfHeal=1|对照受伤步兵离开交战后的存活与回复速度，和先占油井比较。队伍无步兵时下调|
|CASLAB|秘密科技实验室 / Tech Secret Lab|Y|[条](https://cnc.fandom.com/wiki/Tech_secret_lab)|SecretLab=yes|占领后重新枚举可生产项，不预设研究结果。赠予项目不可负担或重复时不预订队列|
|CAPOWR|科技发电厂 / Tech Power Plant|Y|[索](https://gist.github.com/jet-logic/718f07edc99f0b4d0075eceb4f99bfc8)|Power=200|对照占领前后电力和停摆设施恢复，失去时重算余量。已长期供电富余则与占井比较|
