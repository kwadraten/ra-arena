# 腾讯云 SA3 64 核按量云端消融调度

[cloud_cvm.py](cloud_cvm.py) 为纯 Python 标准库编写的腾讯云 CVM 按量计费（`POSTPAID_BY_HOUR`）消融编排器，针对 64 核 SA3 Linux 实例（默认 `SA3.16XLARGE128`）执行完整闭环生命周期。默认不发起任何变更操作，所有创建与销毁命令均须显式传入 `--execute`；`run` 还须额外传入 `--allow-training`。

## 生命周期与计费安全

完整执行流程：

```
InquiryPriceRunInstances 询价与预算校验
  → RunInstances（固定 ClientToken + ares-batch/managed-by 标签，POSTPAID_BY_HOUR）
  → DescribeInstances 轮询等待全部 RUNNING
  → 将 ablation design 按轮分片上传至 K 台节点并行跑局
  → 回传 trials.jsonl + manifest.json，逐分片核对 SHA-256 摘要与 pair_id 完整性并合并
  → finally 块强制执行 TerminateInstances 直接销毁（不进回收站）
  → 查漏审计（cvm:DescribeInstances + vpc:DescribeAddresses + cbs:DescribeDisks）
```

* **严禁使用 `StopInstances`**：按量计费实例关机后仍会继续产生云盘、公网 EIP 及部分关联资源费用（即使在部分 VPC 省钱停机模式下也无法免除存储与网络占位计费）。本工具从接口白名单层禁止 `StopInstances`，仅调用 `TerminateInstances` 彻底销毁实例。
* **存储随实例释放**：`POSTPAID_BY_HOUR` 系统盘随实例自动销毁；若通过 `--data-disk-gb` 挂载额外数据盘，固定写入 `"DeleteWithInstance": true`，并为实例与云盘同时打上 `ares-batch=<batch>` 与 `managed-by=ares-ablation` 标签。
* **幂等创建与状态落盘**：创建前先将确定性 `ClientToken`（≤ 64 字符 ASCII）写入 `runs/<batch>/cvm_state.json`，避免超时重试导致重复开机。即使跑局中发生 SSH 异常或 `KeyboardInterrupt`，`finally` 也会立即销毁已建实例并执行漏计费审计（除非显式指定 `--keep-on-error` 保留现场）。

## 凭据与传输后端

工具仅从环境变量读取密钥，严禁将 `SecretId`、`SecretKey` 或 `Token` 写入磁盘、标准输出、`cvm_state.json` 或任何清单：

* `TENCENTCLOUD_SECRET_ID`：必填。
* `TENCENTCLOUD_SECRET_KEY`：必填。
* `TENCENTCLOUD_TOKEN`：可选临时安全凭证令牌。

支持两种传输后端（`--transport`）：

* `tc3`（默认）：纯标准库实现腾讯云 API v3 `TC3-HMAC-SHA256` 签名与 HTTPS POST，零第三方依赖。
* `tccli`：调用本机已安装的 `tccli <service> <Action> --region <region> --cli-input-json ...`。

## 常用命令

所有写操作未带 `--execute` 时仅打印 dry-run 计划，不调用云端变更接口。

```powershell
# 1. 仅预览询价与开机载荷（不花钱、不发请求）
python -B research/verification/cloud_cvm.py inquiry --batch ares-sa3-01 --region ap-guangzhou --zone ap-guangzhou-6 --count 2 --max-hourly-cny 30.0

# 2. 实盘询价并校验预算上限
python -B research/verification/cloud_cvm.py inquiry --batch ares-sa3-01 --region ap-guangzhou --zone ap-guangzhou-6 --count 2 --max-hourly-cny 30.0 --execute

# 3. 本地预切分 design.json 为 4 个分片
python -B research/verification/cloud_cvm.py plan-shards --design runs/ablation-design.json --shards 4 --out runs/ablation-shards

# 4. 全流程按量实跑（默认 32 并发/64 核节点，跑完自动销毁并审计）
python -B research/verification/cloud_cvm.py run --batch ares-sa3-01 --design runs/ablation-design.json --count 2 --max-hourly-cny 30.0 --jobs 32 --ssh-key ~/.ssh/ares_cvm --execute --allow-training

# 5. 手动兜底销毁与只读查漏审计
python -B research/verification/cloud_cvm.py terminate --state runs/ares-sa3-01/cvm_state.json --execute
python -B research/verification/cloud_cvm.py audit --batch ares-sa3-01 --region ap-guangzhou
```

## Linux 节点准备与原版资源挂载

Linux 区分大小写。将正版 YR 目录（如独立云盘、对象存储或内网安全传输）挂载到云节点后，须确保 `$YR_DIR`（默认 `<repo>/runtime/yr`）内包含以下 7 个**全小写**文件：

* `gamemd.exe`
* `ra2.mix`
* `ra2md.mix`
* `multimd.mix`
* `expandmd01.mix`
* `langmd.mix`
* `language.mix`

在 64 核 SA3 Ubuntu/Debian 节点上使用 [cloud_bootstrap.sh](cloud_bootstrap.sh) 检查环境并构建 Linux 裁判与宿主：

```bash
bash research/verification/cloud_bootstrap.sh --check --yr-dir /path/to/yr
bash research/verification/cloud_bootstrap.sh --check --build --yr-dir /path/to/yr
```

本地单元测试（纯合成桩客户端，不访问外网或真实云账户）：

```powershell
python -W default -B -m unittest research/verification/test_cloud_cvm.py
```
