# RA Arena C++20 最小程序

用 `arena.toml` 查询观测字段、命令和回复规则。程序只处理本席观测，逐步从 `actions` 选择本步 ID，或根据己方对象的 `capabilities` 和当前别名构造请求。

在当前目录编译并用合成观测检查一次握手和决策。

```sh
clang++ -std=c++20 main.cpp -o bot
(printf 'BOOT\n'; cat observation.json) | ./bot
```

Windows PowerShell 可用以下命令。

```powershell
clang++ -std=c++20 main.cpp -o bot.exe
@("BOOT", (Get-Content -Raw observation.json).Trim()) | ./bot.exe
```

第一行应为 `ready`，第二行应与 `expected.json` 的内容一致。运行期间 stdout 只写协议。使用 `ra_arena::run` 时，返回空向量表示等待。只提交自己的 C++ 源码、必要头文件与 `bot.json`。
