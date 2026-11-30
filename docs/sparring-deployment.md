# 封装陪练 bot 与部署

目标是阻止有 shell／文件访问权限的参赛代理**随手查看**陪练源码；不是正式裁判隔离，也不承诺抵抗逆向。不要用 `hidden: true` 代替账号和文件权限：它只关闭源码快照及详细错误，不能隐藏代理已可读取的文件。

## 构建与封装

主办方在可信主机上从私有备份将源码恢复至 `sparring/<名称>/`。开发示例引用该目录，正式参赛示例只用封装产物；`sparring/` 不随 Git checkout 提供源码。`RaArena self-test` 没有本地陪练时只运行平台和合成夹具自测。

若以 GitHub Release 发布可复用的运行产物，版本号使用发布日期 `YYYYmmdd`，同日多版本追加 `-a`、`-b` 等后缀。不要发布陪练源码或内部评测产物。

在可信机器上预先构建每个平台的 Native AOT stub（与 Arena 使用同一份 LuaWorker、Lua-CSharp 0.5.8、同样的查询沙箱及指令预算）。stub 与 `dotnet/LuaBotWorker` 都以 .NET 10（运行时 10.0.15）编译，需要 .NET 10 SDK；Arena 编排本身仍是 .NET 8。升级 AOT 运行时版本后需要重新 publish 这两个程序：

```powershell
# Windows x64：在已安装 MSVC C++ 工具和 Windows SDK 的开发人员终端中运行。
dotnet publish dotnet/SealedBot -c Release -r win-x64 -p:PublishAot=true -o runtime/sealed-stubs/win-x64
dotnet run --project dotnet/Arena -c Release -- seal --bot sparring/iron --out runtime/iron.exe --name iron --version 1.0
dotnet run --project dotnet/Arena -c Release -- self-test
```

```sh
# 在 x86_64 Linux 上，按 .NET Native AOT 要求安装 clang、zlib 开发包等。
dotnet publish dotnet/SealedBot -c Release -r linux-x64 -p:PublishAot=true -o runtime/sealed-stubs/linux-x64
dotnet run --project dotnet/Arena -c Release -- seal --bot /root/arena-private/iron --out /root/arena-private/iron-sealed
```

`--bot` 填写[多文件目录](multifile-bot.md)，`--entry` 可覆盖目录入口，`--name` / `--version` 可覆盖元数据。`--out` 必须是新文件。默认从 `runtime/sealed-stubs/<RID>` 选当前系统 stub；可用 `--stub FILE` 指定预构建的其他平台 stub。封装本身只需已构建的 Arena 和 stub，不需要编译器或 .NET SDK；Native AOT 产物执行时也不需要 .NET runtime 安装。

`seal` 将 Brotli 压缩的 Lua 快照用 AES-256-GCM 加密，每个产物随机生成密钥与 nonce。密钥和密文一同写入 stub 的固定大小资源槽位，进程启动后从已映射资源读入内存，不需要重新打开自身可执行文件，也不把明文写入磁盘。拥有文件的人也拥有密钥，所以这不是秘密存储、代码签名或来源认证。需要签名时在封装后签，不能把已签名程序当作 stub。始终使用可信的 stub，并与当前 Arena 版本一起重新构建分发。

Windows x64 已验证 Native AOT。Linux 构建与 `0711` 权限部署需在目标环境实测；不要用需要打开自身文件的托管启动器替代此处的 Native AOT 产物。

## Linux：管理员封装，代理只执行

让 root／管理员持有真实源码与构建输入，目录 `0700`、源码不发给代理。不在代理账号权限下做封装，也不把 `.lua`、工作区、缓存、PDB／调试文件与日志放进它可读的目录。在管理员环境编译、封装、取哈希，然后部署：

```sh
# 管理员执行；代理使用另一个无 sudo、无 CAP_SYS_PTRACE 的普通账号。
install -d -o root -g root -m 0755 /opt/ra-arena/sparring
sha256sum /root/arena-private/iron-sealed
install -o root -g root -m 0711 /root/arena-private/iron-sealed /opt/ra-arena/sparring/iron
```

`0711` 允许管理员读写及执行，其他用户只能执行。Linux 对无读取权限的 ELF 可执行文件进行 `execve` 时会把进程标为不可由普通用户转储；在默认安全设置下限制同账号 `ptrace` 和通过 `/proc/<pid>/exe` 复制。在目标账号下检查 `test -x` 成功、`test -r` 失败，再试跑对局。不要设置 setuid，也不要让可执行文件或父目录可由代理写入。读取权限、管理员权限、漏洞、加载器／环境注入或更深入的逆向都不在这道防线的保证范围内。

在**可信**练习配置中用 `trustedBots: true`（或管理员提供 `--allow-exe-bots`）。下面是 `bots` 中的陪练条目：把 `sha256` 换成上一步的 64 位十六进制摘要。Arena 在可读时自行算哈希并比较；遇到因权限无法读取的可执行文件时，manifest 使用管理员提供的哈希（**声明值，运行时未验证**）。

```json
{
  "kind": "exe",
  "path": "/opt/ra-arena/sparring/iron",
  "sha256": "<由管理员填入 SHA-256>"
}
```

练习输出只保留公开 Lua bot 的源码；可执行 bot 只记录名字、类型、版本（若提供）和哈希，不复制源码或程序。错误只暴露类别。隐藏 Lua 和可执行 bot 永远不生成[逐步 trace](trace.md)。代理仍可以修改自己有权修改的裁判或练习结果；**正式评分应放到独立裁判服务／环境**，本项目不在此实现。

## Windows

用独立账号与 NTFS ACL 保护源码和构建目录，避免给代理管理员权限。Windows 不提供这里依赖的 Linux `0711`／进程不可转储组合；Job 内存和进程数限制也不是保密措施。可读二进制只能阻止随手翻源码。需要更强隔离的评测优先用 Linux。
