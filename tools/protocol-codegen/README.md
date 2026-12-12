# RA Arena 动作生成器

在仓库根目录使用 Python 3.11 或更高版本，无需安装第三方包。

```sh
python tools/protocol-codegen/generate.py
python tools/protocol-codegen/generate.py --check
python tests/protocol/test_codegen.py
python tests/protocol/check_sdk.py
dotnet run --project dotnet/Arena -- self-test
cargo test --locked -p ra-arena-vera --lib
```

修改 [actions.toml](../../protocol/actions.toml) 后执行第一条命令。默认写入 C# 和 Rust 生成文件，并仅替换 C++ 单头文件中标记的生成区。`--check` 只比较，过期或定义错误时返回非零。C++ 测试默认用 clang++，可传入兼容的编译器路径作为首个参数。

`schema = 1` 的 `parameterized` 是有序数组。每个条目有三个必填字段。名称 `name` 必须对应 [VR1 绑定](../../protocol/transport/vr1.toml) 中的动作，`actor` 取 `unit` 或 `building`，`shape` 取 `self`、`cell` 或 `object`。顺序决定 VR1 能力行的输出顺序。对象请求还须指定 `target`，远程行军用 `terrain` 声明探索地图规则。超武由独立的类型和目标模式授权，不能写入此数组。

`candidates` 列出可由 host 提供的普通候选，`public` 在内部和公开名称不同时指定公开名称。`batch` 声明批次互斥键。生成器为 C# 生成候选形状和请求目标检查，为 Rust 生成 Kind、顺序和生产类别映射，两端共同生成互斥键。

本生成器暂不生成引擎动态合法性检查、观测编解码或 WASM 绑定。修改行为时先查阅[兼容性用例](../../tests/protocol/README.md)，不要从生成结果覆盖固定样例。
