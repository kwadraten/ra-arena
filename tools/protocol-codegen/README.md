# RA Arena 协议生成器

在仓库根目录使用 Python 3.11 或更高版本，无需安装第三方包。

```sh
python tools/protocol-codegen/generate.py
python tools/protocol-codegen/generate.py --check
python tests/protocol/test_codegen.py
python tests/protocol/check_sdk.py
python tests/protocol/check_package.py
dotnet run --project dotnet/Arena -- self-test
cargo test --locked -p ra-arena-vera --lib --test public_model
moon -C examples/moonbit-sdk check --target wasm
```

用 `python tools/protocol-codegen/generate.py --package-cpp runtime/cpp-kit` 向新目录或空目录输出 C++ 选手包。生成物过期时打包会失败。包内只包含公开定义、单头文件、模板、合成输入与预期输出、说明及 SHA-256 清单。

修改 [protocol](../../protocol) 下的定义后执行第一条命令。默认写入各语言生成文件，并替换 C++ 单头文件、Rust 观测写入器和 C# 观测读取器中标记的生成区。`--check` 只比较，过期或定义错误时返回非零。C++ 测试默认用 clang++，可传入兼容的编译器路径作为首个参数。

[types.toml](../../protocol/types.toml) 规定观测类型。数组后缀为 `[]`，`optional` 允许 JSON 省略字段，`default` 只描述构造对象时的默认值，不能据此省略线上必填字段。`units` 定义逻辑帧、决策步、格、资金和百分比等单位。`states` 列出已知的访问权限、规则状态和目标状态，接收方仍可保留未知字符串。生成器依赖排序后输出 C# 记录、C++ `ra_arena::model`、Rust Serde 结构和 MoonBit 结构。Rust 测试用独立 JSON 比较往返内容。

[场景定义](../../protocol/transport/scenario.toml) 与公开类型、协商版本及 WASM 目标槽位共同校验，生成 C# 裁判和 Rust 主机的版本、阶段上限和帧边界检查。中间阶段必须结束在决策帧，最终期限可以位于任意逻辑帧。选手包仅公开单位、状态等公开定义，不包含主办方场景配置。

[messages.toml](../../protocol/messages.toml) 规定握手、状态、回复、错误类别和各项上限。`raw` 字段保留 JSON 的缺省和显式空值差别。生成器输出 C# 协商与回复校验、C++ 的握手、动作与错误回复、回调输入和输出检查、`MatchCache` 以及 WASM worker 的规则更新检查。C++ 本地解析器的递归深度上限由 `profiles/cpp.toml` 的 `json_depth` 指定。全量快照替换当前席位的规则，增量只能从缓存的修订号增加 1，每种类型只能新增一次。校验失败时保留原有规则和修订号。C++ 的 `revision()` 返回当前修订号，首次收到快照前返回 0。`info()` 返回最近一次更新，跨增量查询单个类型时用 `type(code)`。

新增 `MatchInfo` 字段时在 `messages.toml` 的 `match_delivery` 中指定唯一归属。固定字段在同一席位的一局中保持不变，可变字段按值比较，派生字段由裁判计算。若上一个增量未送达，下一次决策会按当前帧补发全量快照。没有变化且接收方已同步时省略更新。

[actions.toml](../../protocol/actions.toml) 中 `schema = 1` 的 `parameterized` 是有序数组。每个条目有三个必填字段。名称 `name` 必须对应 [VR1 绑定](../../protocol/transport/vr1.toml) 中的动作，`actor` 取 `unit` 或 `building`，`shape` 取 `self`、`cell` 或 `object`。顺序决定 VR1 能力行的输出顺序。对象请求还须指定 `target`，远程行军用 `terrain` 声明探索地图规则。超武由独立的类型和目标模式授权，不能写入此数组。

`candidates` 列出可由 host 提供的普通候选，`guard` 选择该候选的动态授权检查，`public` 在内部和公开名称不同时指定公开名称。`batch` 声明批次互斥键。生成器为 C# 生成候选形状、授权分派、请求目标检查和回复解析，为 Rust 生成 Kind、顺序和生产类别映射，两端共同生成互斥键。

[vr1.toml](../../protocol/transport/vr1.toml) 的 `rows` 指定行标签与字段顺序，`tails` 指定可选扩展，`limits` 指定字节与行数上限。生成器同时更新 `view.rs` 中的格式串、`NativeView.cs` 中的列表模式和 `BotProtocol.g.cs` 中的上限。保留 `/* VR1:... */`、`/* tag:... */` 和 `/* limits:... */` 标记，后面紧跟的字面量或模式由生成器维护。地形缓存合并地类和扩展，控制行和己方对象行在同一预算内写出。扩展值的采集、可见性和动态合法性仍由运行时处理。兼容版本不能随意调换字段，修改布局须同步检查共用这些行的 YR1 读取路径。

同一文件的 `reply` 指定控制器回复、字段与尾部顺序、批次分隔符和字节上限。生成器输出裁判的 `Vr1Orders` 及 host 的 `protocol.gen.rs`。Rust 解析器按动作范围校验参数形状、按 `messages.toml` 限制坐标与每步指令数量。解析成功后仍须由引擎核对本席权限。两端使用 `tests/protocol/candidates.json` 中的同一组独立样例。

[view.toml](../../protocol/transport/view.toml) 指定各版本的列顺序、标志位和回退条件。[grid.toml](../../protocol/transport/grid.toml) 定义地形载荷。生成器输出 C# VIEW 编码与 C++ 解码，共用 GRID 常量。基础整数、符号表和位图读写由各语言运行库实现。引擎动态合法性检查与上游 WASM 绑定独立维护。修改行为时先查阅[兼容性用例](../../tests/protocol/README.md)，不要从生成结果覆盖固定样例。

## MoonBit 绑定

`python tools/protocol-codegen/generate.py --package-moonbit runtime/moonbit-kit` 将公开定义和三个示例导出到新目录或空目录。在包目录运行 `python selftest.py --worker PATH_TO_WORKER` 编译并驱动示例。

`wasm_abi.py` 从 VERA20K 的 ABI、加载器和宿主读写代码提取编号、参数签名、长度和偏移。[ABI 快照](../../protocol/generated/wasm-abi.json) 的 `source` 对应回放模块记录的引擎版本、上游提交及本地补丁版本。`moon_bindings.py` 校验参数与缓冲区宽度，按 [WASM 配置](../../protocol/profiles/wasm.toml) 中的 `page_capacity` 生成固定长度的输出数组。修改包装函数时编辑 [SDK 模板](sdk.mbt.in)，重新生成 `sdk.mbt` 后再测试。查询、筛选和订单缓冲区的字节偏移按 8 字节槽换算，两个 32 位字段共享槽时须保留高低位顺序。

## WASM 能力表

`protocol/wasm/arena.toml` 将本席可用的属性和订单绑定到公开观测字段、候选和参数请求。生成器从 VERA20K 提取编号和签名，与 `protocol/profiles/wasm.toml` 核对，再生成 `protocol/generated/wasm-abi.json` 的完整支持状态和五组查询。选手包只包含开放子集。新增绑定时同步更新 worker 实现和独立编号测试。

`ra-arena-wasm-worker --capabilities` 输出编译时嵌入的完整表。`ra-arena-wasm-worker bot.wasm --check` 预检模块，列出导入、回调、未使用的函数导出和仍需运行时验证的项目。预检不执行回调，无法证明动态参数合法。
