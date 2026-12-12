# RA Arena 协议兼容性基线

[运行命令](../../tools/protocol-codegen/README.md)覆盖 C# 裁判、Rust host、单头文件 SDK 和生成器。这里的样例均为合成数据。`view4.json` 为一行完整的 JSON 观测，`view4.hex` 为独立按小端布局构造的同一帧，含 ASCII 帧头和换行。`view1.hex`、`view2.hex` 去掉地图、盟友和倒计时，VIEW1 还省略星级。`view3.hex` 不带倒计时。`grid1.hex` 用 JSON 元数据和位图表示完整观测。这些向量不由生成器更新。

| 数据或规则 | host 与裁判 | 选手接口与检查 |
| --- | --- | --- |
| 席位与时钟 | `view.rs` 输出本席 VR1，`NativeView.Filter` 投影 `players`、`frame`、`rally`，裁判提供 `tick`、`maxOrdersPerStep` | `BinaryBotView` 与 SDK `view_decoder` 按 tick、frame、上限、集结点、经济、各行数组、位图读写 |
| 对象与地形 | `NativeView` 分开本方单位、建筑、敌军、中立建筑、盟友和地形。别名只按当步快照授权 | VIEW2 追加己方单位星级，VIEW3 追加盟友和探索地图，VIEW4 追加本席超武计时。旧格式无法承载探索地图或非空计时器时回退到 JSON |
| 生产与候选 | host 发布订单，裁判提供 `production`、`actions` 和当步 ID | `BotSession` 按生产类别、对象、墙格或本席超武通道去重。空数组与单个 wait 等价 |
| 参数化请求 | `actions.rs` 计算能力，`view.rs` 输出 c 行。全局 19 种，单行上限 17，之后再检查执行者类型。当前单位有 15 种潜在能力，建筑有 4 种 | `NativeView.ResolveRequest` 检查 tick、能力、对象和坐标。march 系列仅在缺少探索地图时要求实时地形样本。超武看 `superweapons`，计时器不授权 |
| 执行 | `protocol.rs` 按 scope 解码数字参数，`View::offers` 和 `Checks` 复核 | SDK 构造器只拼接请求。候选和请求都不保证实际执行 |
| 进程消息 | `BotProtocol` 限制 UTF-8 行长，`BotSession` 先发 BOOT 并要求 ready v2，随后接收 act 或 error | `SelfTestBot`、`BotPackagingTest` 和 `ProtocolTest` 覆盖 EOF、换行、握手、错误分类与批量互斥。SDK 忽略未知观测字段，裁判拒绝未知回复字段 |

`ProtocolTest` 逐字节检查裁判编码和 JSON 回退。`check_sdk.py` 将五个固定二进制帧和带未知字段的 JSON 连续送入同一个 C++ 进程，检查握手、解码结果与请求串。
