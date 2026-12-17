"""Tencent Cloud CVM SA3 64-core on-demand ablation orchestrator.

Implements the full POSTPAID_BY_HOUR lifecycle:
  InquiryPriceRunInstances -> RunInstances -> DescribeInstances (RUNNING)
  -> sharded remote execution -> result verification & merge
  -> TerminateInstances -> post-destroy leak audit (CVM + EIP + CBS).

Stdlib-only Python. Never stores, logs, or writes credentials to disk,
stdout, manifests, or state files. Never calls StopInstances.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
from datetime import datetime, timezone
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[5]

DEFAULT_REGION = "ap-guangzhou"
DEFAULT_ZONE = "ap-guangzhou-6"
DEFAULT_INSTANCE_TYPE = "SA3.16XLARGE128"
DEFAULT_IMAGE_ID = "img-487zeit5"
DEFAULT_SYSTEM_DISK_TYPE = "CLOUD_PREMIUM"
DEFAULT_SYSTEM_DISK_SIZE = 50
DEFAULT_DATA_DISK_TYPE = "CLOUD_PREMIUM"
DEFAULT_DATA_DISK_GB = 0
DEFAULT_JOBS = 32
DEFAULT_SSH_USER = "ubuntu"
CHARGE_TYPE = "POSTPAID_BY_HOUR"
MANAGED_BY_TAG = "ares-ablation"
MAX_INSTANCE_BATCH = 100

SERVICE_CONFIG = {
    "cvm": {"host": "cvm.tencentcloudapi.com", "version": "2017-03-12"},
    "vpc": {"host": "vpc.tencentcloudapi.com", "version": "2017-03-12"},
    "cbs": {"host": "cbs.tencentcloudapi.com", "version": "2017-03-12"},
}

# Only explicitly sanctioned lifecycle actions may be dispatched.
ALLOWED_ACTIONS = {
    "cvm": frozenset({
        "InquiryPriceRunInstances",
        "RunInstances",
        "DescribeInstances",
        "TerminateInstances",
    }),
    "vpc": frozenset({"DescribeAddresses"}),
    "cbs": frozenset({"DescribeDisks"}),
}

TERMINAL_BAD_STATES = frozenset({
    "LAUNCH_FAILED",
    "STOPPED",
    "SHUTDOWN",
    "TERMINATING",
    "TERMINATED",
})


class CloudCvmError(RuntimeError):
    """Base error for cloud CVM orchestration."""


class CloudApiError(CloudCvmError):
    """Tencent Cloud API error response or transport failure."""

    def __init__(self, code, message, request_id=""):
        self.code = str(code)
        self.message = str(message)
        self.request_id = str(request_id)
        suffix = f" (RequestId={self.request_id})" if self.request_id else ""
        super().__init__(f"[{self.code}] {self.message}{suffix}")


class BudgetExceededError(CloudCvmError):
    """Raised before RunInstances when hourly cost exceeds --max-hourly-cny."""


class InstanceLaunchError(CloudCvmError):
    """Raised when an instance enters a failed or unexpected state."""


class VerificationError(ValueError):
    """Raised when shard manifests, digests, or pair counts fail verification."""


def _check(ok, msg):
    if not ok:
        raise ValueError(msg)


def _read_json(path, limit=64 << 20):
    p = Path(path)
    with p.open("rb") as f:
        data = f.read(limit + 1)
    _check(len(data) <= limit, f"oversized JSON file: {p}")
    return json.loads(data.decode("utf-8-sig"))


def _write_json_x(path, doc):
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    with p.open("x", encoding="utf-8") as f:
        json.dump(doc, f, ensure_ascii=False, indent=2)
        f.write("\n")


def _atomic_write_json(path, doc):
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(
        dir=str(p.parent), prefix=f".{p.name}.", suffix=".tmp"
    )
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(doc, f, ensure_ascii=False, indent=2)
            f.write("\n")
        os.replace(tmp_path, p)
    except BaseException:
        try:
            tmp_path.unlink(missing_ok=True)
        except OSError:
            pass
        raise


def init_batch_state(state_path, doc):
    """Exclusively create cvm_state.json for a new batch."""
    _write_json_x(state_path, doc)


def save_batch_state(state_path, doc):
    """Atomically update cvm_state.json."""
    _atomic_write_json(state_path, doc)


def load_batch_state(state_path):
    """Load cvm_state.json."""
    return _read_json(state_path)


def _redact(text, extra_secrets=()):
    out = str(text)
    candidates = list(extra_secrets)
    for env_name in (
        "TENCENTCLOUD_SECRET_ID",
        "TENCENTCLOUD_SECRET_KEY",
        "TENCENTCLOUD_TOKEN",
    ):
        val = os.environ.get(env_name, "").strip()
        if val:
            candidates.append(val)
    for val in candidates:
        if val:
            out = out.replace(str(val), "[REDACTED]")
    return out


def _resolve_credentials(secret_id=None, secret_key=None, token=None):
    sid = (secret_id if secret_id is not None else os.environ.get("TENCENTCLOUD_SECRET_ID", "")).strip()
    skey = (secret_key if secret_key is not None else os.environ.get("TENCENTCLOUD_SECRET_KEY", "")).strip()
    tok = (token if token is not None else os.environ.get("TENCENTCLOUD_TOKEN", "")).strip()
    if not sid or not skey:
        raise CloudCvmError(
            "Missing credentials: set TENCENTCLOUD_SECRET_ID and TENCENTCLOUD_SECRET_KEY"
        )
    return sid, skey, (tok or None)


def _validate_action(service, action):
    if service not in SERVICE_CONFIG:
        raise ValueError(f"unsupported Tencent Cloud service: {service}")
    if action not in ALLOWED_ACTIONS[service]:
        raise ValueError(f"disallowed action {service}:{action}")
    return SERVICE_CONFIG[service]


def tc3_sign_headers(
    secret_id,
    secret_key,
    service,
    host,
    action,
    version,
    region,
    payload_str,
    timestamp,
    token=None,
):
    """Compute Tencent Cloud API v3 TC3-HMAC-SHA256 request headers."""
    if not secret_id or not secret_key:
        raise CloudCvmError("secret_id and secret_key must be non-empty")
    ts = int(timestamp)
    date = datetime.fromtimestamp(ts, tz=timezone.utc).strftime("%Y-%m-%d")
    ct = "application/json; charset=utf-8"

    canonical_headers = (
        f"content-type:{ct}\n"
        f"host:{host}\n"
        f"x-tc-action:{action.lower()}\n"
    )
    signed_headers = "content-type;host;x-tc-action"
    hashed_payload = hashlib.sha256(payload_str.encode("utf-8")).hexdigest()
    canonical_request = (
        f"POST\n/\n\n{canonical_headers}\n{signed_headers}\n{hashed_payload}"
    )

    algorithm = "TC3-HMAC-SHA256"
    credential_scope = f"{date}/{service}/tc3_request"
    hashed_canonical = hashlib.sha256(canonical_request.encode("utf-8")).hexdigest()
    string_to_sign = f"{algorithm}\n{ts}\n{credential_scope}\n{hashed_canonical}"

    secret_date = hmac.new(
        ("TC3" + secret_key).encode("utf-8"),
        date.encode("utf-8"),
        hashlib.sha256,
    ).digest()
    secret_service = hmac.new(
        secret_date, service.encode("utf-8"), hashlib.sha256
    ).digest()
    secret_signing = hmac.new(
        secret_service, b"tc3_request", hashlib.sha256
    ).digest()
    signature = hmac.new(
        secret_signing, string_to_sign.encode("utf-8"), hashlib.sha256
    ).hexdigest()

    authorization = (
        f"{algorithm} Credential={secret_id}/{credential_scope}, "
        f"SignedHeaders={signed_headers}, Signature={signature}"
    )
    headers = {
        "Authorization": authorization,
        "Content-Type": ct,
        "Host": host,
        "X-TC-Action": action,
        "X-TC-Timestamp": str(ts),
        "X-TC-Version": version,
    }
    if region:
        headers["X-TC-Region"] = region
    if token:
        headers["X-TC-Token"] = token
    return headers


def _parse_tc_response(raw_body):
    try:
        doc = json.loads(raw_body)
    except json.JSONDecodeError as exc:
        raise CloudApiError("InvalidJson", f"unparseable API response: {exc}") from exc
    if not isinstance(doc, dict):
        raise CloudApiError("InvalidResponse", "API response must be a JSON object")
    resp = doc.get("Response", doc)
    if not isinstance(resp, dict):
        raise CloudApiError("InvalidResponse", "API Response field must be an object")
    if "Error" in resp and resp["Error"]:
        err = resp["Error"]
        raise CloudApiError(
            err.get("Code", "ApiError"),
            _redact(err.get("Message", "unknown error")),
            resp.get("RequestId", ""),
        )
    return resp


class Tc3Client:
    """Pure-stdlib Tencent Cloud API v3 HTTPS POST client."""

    def __init__(
        self,
        *,
        secret_id=None,
        secret_key=None,
        token=None,
        timeout_s=30,
        urlopen_fn=None,
    ):
        self._secret_id = secret_id
        self._secret_key = secret_key
        self._token = token
        self.timeout_s = timeout_s
        self._urlopen = urlopen_fn or urllib.request.urlopen

    def call(self, service, action, params=None, region=DEFAULT_REGION):
        cfg = _validate_action(service, action)
        sid, skey, tok = _resolve_credentials(
            self._secret_id, self._secret_key, self._token
        )
        host = cfg["host"]
        version = cfg["version"]
        payload_str = json.dumps(
            params or {}, separators=(",", ":"), ensure_ascii=False
        )
        timestamp = int(time.time())
        headers = tc3_sign_headers(
            sid, skey, service, host, action, version, region, payload_str, timestamp,
            token=tok,
        )
        req = urllib.request.Request(
            url=f"https://{host}/",
            data=payload_str.encode("utf-8"),
            headers=headers,
            method="POST",
        )
        try:
            with self._urlopen(req, timeout=self.timeout_s) as resp:
                body = resp.read().decode("utf-8")
        except urllib.error.HTTPError as exc:
            raw = exc.read().decode("utf-8", errors="replace") if exc.fp else str(exc)
            raise CloudApiError(
                f"HTTP_{exc.code}", _redact(raw, (sid, skey, tok))
            ) from exc
        except urllib.error.URLError as exc:
            raise CloudApiError(
                "NetworkError", _redact(exc.reason, (sid, skey, tok))
            ) from exc
        return _parse_tc_response(body)


class TccliClient:
    """Tencent Cloud CLI (`tccli`) transport backend."""

    def __init__(self, *, runner=None, timeout_s=60):
        self._runner = runner or subprocess.run
        self.timeout_s = timeout_s

    def call(self, service, action, params=None, region=DEFAULT_REGION):
        _validate_action(service, action)
        payload_str = json.dumps(params or {}, ensure_ascii=False)
        cmd = [
            "tccli",
            service,
            action,
            "--region",
            region,
            "--cli-input-json",
            payload_str,
        ]
        try:
            proc = self._runner(
                cmd,
                capture_output=True,
                text=True,
                timeout=self.timeout_s,
                check=False,
            )
        except OSError as exc:
            raise CloudApiError("TccliExecError", _redact(exc)) from exc
        if proc.returncode != 0:
            msg = (proc.stderr or proc.stdout or f"exit code {proc.returncode}").strip()
            raise CloudApiError("TccliFailed", _redact(msg))
        return _parse_tc_response(proc.stdout)


def make_client(transport="tc3", **kwargs):
    if transport == "tc3":
        return Tc3Client(**kwargs)
    if transport == "tccli":
        return TccliClient(**kwargs)
    raise ValueError(f"unsupported transport: {transport}")


def client_token_for_batch(batch_id):
    """Deterministic ASCII ClientToken <= 64 chars for idempotent RunInstances."""
    _check(isinstance(batch_id, str) and batch_id.strip(), "batch_id must be non-empty")
    digest = hashlib.sha256(batch_id.encode("utf-8")).hexdigest()[:16]
    slug = re.sub(r"[^A-Za-z0-9_-]", "-", batch_id).strip("-_")[:38] or "batch"
    token = f"ares-{slug}-{digest}"[:64]
    return token


def batch_tags(batch_id):
    return [
        {"Key": "ares-batch", "Value": batch_id},
        {"Key": "managed-by", "Value": MANAGED_BY_TAG},
    ]


def tag_specifications(batch_id):
    tags = batch_tags(batch_id)
    return [
        {"ResourceType": "instance", "Tags": [dict(t) for t in tags]},
    ]


def build_instance_payload(
    *,
    batch_id,
    zone=DEFAULT_ZONE,
    instance_type=DEFAULT_INSTANCE_TYPE,
    image_id=DEFAULT_IMAGE_ID,
    count=1,
    system_disk_type=DEFAULT_SYSTEM_DISK_TYPE,
    system_disk_size=DEFAULT_SYSTEM_DISK_SIZE,
    data_disk_gb=DEFAULT_DATA_DISK_GB,
    data_disk_type=DEFAULT_DATA_DISK_TYPE,
    charge_type=CHARGE_TYPE,
    vpc_id=None,
    subnet_id=None,
    security_group_ids=None,
    bandwidth_mbps=0,
    key_ids=None,
    include_client_token=True,
):
    """Build safe-by-default POSTPAID_BY_HOUR CVM payload for Inquiry/RunInstances."""
    if charge_type != CHARGE_TYPE:
        raise ValueError(
            f"only {CHARGE_TYPE} is permitted (got {charge_type!r}); PREPAID is forbidden"
        )
    _check(isinstance(count, int) and count >= 1, "count must be >= 1")
    _check(isinstance(system_disk_size, int) and system_disk_size >= 20, "system_disk_size must be >= 20")
    _check(isinstance(data_disk_gb, int) and data_disk_gb >= 0, "data_disk_gb must be >= 0")
    _check(isinstance(bandwidth_mbps, int) and bandwidth_mbps >= 0, "bandwidth_mbps must be >= 0")
    _check(bool(instance_type), "instance_type must be non-empty")
    _check(bool(image_id), "image_id must be non-empty")

    payload = {
        "Placement": {"Zone": zone},
        "InstanceChargeType": CHARGE_TYPE,
        "InstanceType": instance_type,
        "ImageId": image_id,
        "InstanceCount": count,
        "SystemDisk": {
            "DiskType": system_disk_type,
            "DiskSize": system_disk_size,
        },
        "TagSpecification": tag_specifications(batch_id),
    }
    if data_disk_gb > 0:
        payload["DataDisks"] = [
            {
                "DiskType": data_disk_type,
                "DiskSize": data_disk_gb,
                "DeleteWithInstance": True,
            }
        ]
    if vpc_id or subnet_id:
        vpc = {}
        if vpc_id:
            vpc["VpcId"] = vpc_id
        if subnet_id:
            vpc["SubnetId"] = subnet_id
        payload["VirtualPrivateCloud"] = vpc
    if security_group_ids:
        payload["SecurityGroupIds"] = list(security_group_ids)
    if bandwidth_mbps > 0:
        payload["InternetAccessible"] = {
            "InternetChargeType": "TRAFFIC_POSTPAID_BY_HOUR",
            "InternetMaxBandwidthOut": bandwidth_mbps,
            "PublicIpAssigned": True,
        }
    if key_ids:
        payload["LoginSettings"] = {"KeyIds": list(key_ids)}
    if include_client_token:
        payload["InstanceName"] = f"ares-{batch_id}"[:60]
        payload["ClientToken"] = client_token_for_batch(batch_id)
    return payload


def _pick_unit_price(price_obj):
    if not isinstance(price_obj, dict):
        return 0.0
    val = price_obj.get("UnitPriceDiscount")
    if val is None:
        val = price_obj.get("UnitPrice")
    return float(val) if val is not None else 0.0


def parse_inquiry_price(resp, count):
    """Parse InquiryPriceRunInstances response into hourly CNY breakdown."""
    _check(isinstance(count, int) and count >= 1, "count must be >= 1")
    price = resp.get("Price") if isinstance(resp, dict) else None
    if not isinstance(price, dict) or "InstancePrice" not in price:
        raise CloudApiError(
            "InvalidInquiryResponse",
            "InquiryPriceRunInstances response missing Price.InstancePrice",
        )
    inst_unit = _pick_unit_price(price.get("InstancePrice"))
    bw_obj = price.get("BandwidthPrice")
    bw_unit = _pick_unit_price(bw_obj) if isinstance(bw_obj, dict) else 0.0
    unit_hourly = inst_unit + bw_unit
    total_hourly = unit_hourly * count
    return {
        "instance_unit_cny": inst_unit,
        "bandwidth_unit_cny": bw_unit,
        "unit_hourly_cny": unit_hourly,
        "count": count,
        "total_hourly_cny": total_hourly,
        "currency": "CNY",
    }


def inquire_price(
    client,
    region,
    payload,
    *,
    count,
    max_hourly_cny=None,
):
    """Run InquiryPriceRunInstances and enforce --max-hourly-cny budget guard."""
    inq_payload = dict(payload)
    inq_payload.pop("ClientToken", None)
    inq_payload.pop("InstanceName", None)
    resp = client.call("cvm", "InquiryPriceRunInstances", inq_payload, region)
    summary = parse_inquiry_price(resp, count)
    if max_hourly_cny is not None and summary["total_hourly_cny"] > max_hourly_cny:
        raise BudgetExceededError(
            f"Hourly estimate {summary['total_hourly_cny']:.4f} CNY/h exceeds "
            f"--max-hourly-cny {max_hourly_cny:.4f} CNY/h"
        )
    return summary


def _chunks(items, size=MAX_INSTANCE_BATCH):
    for idx in range(0, len(items), size):
        yield items[idx : idx + size]


def _extract_instance_record(inst):
    pub_ips = inst.get("PublicIpAddresses") or []
    priv_ips = inst.get("PrivateIpAddresses") or []
    placement = inst.get("Placement") or {}
    return {
        "id": inst.get("InstanceId", ""),
        "state": inst.get("InstanceState", ""),
        "public_ip": pub_ips[0] if pub_ips else None,
        "private_ip": priv_ips[0] if priv_ips else None,
        "zone": placement.get("Zone"),
    }


def _describe_instances_by_ids(client, region, instance_ids):
    found = []
    for chunk in _chunks(list(instance_ids)):
        resp = client.call(
            "cvm",
            "DescribeInstances",
            {"InstanceIds": chunk, "Limit": len(chunk)},
            region,
        )
        found.extend(resp.get("InstanceSet") or [])
    return found


def _describe_instances_by_tag(client, region, tag_key, tag_value):
    found = []
    offset = 0
    limit = 100
    while True:
        resp = client.call(
            "cvm",
            "DescribeInstances",
            {
                "Filters": [{"Name": f"tag:{tag_key}", "Values": [tag_value]}],
                "Offset": offset,
                "Limit": limit,
            },
            region,
        )
        batch = resp.get("InstanceSet") or []
        found.extend(batch)
        total = int(resp.get("TotalCount", len(found)))
        if len(batch) < limit or len(found) >= total:
            break
        offset += limit
    return found


def wait_running(
    client,
    region,
    instance_ids,
    timeout_s=600,
    poll_s=5,
    *,
    sleep_fn=time.sleep,
    monotonic_fn=time.monotonic,
):
    """Poll DescribeInstances until every instance reaches RUNNING."""
    expected = list(dict.fromkeys(instance_ids))
    _check(expected, "wait_running requires at least one instance_id")
    deadline = monotonic_fn() + timeout_s
    while True:
        raw_instances = _describe_instances_by_ids(client, region, expected)
        by_id = {inst.get("InstanceId"): inst for inst in raw_instances if inst.get("InstanceId")}
        records = []
        all_running = True
        for iid in expected:
            inst = by_id.get(iid)
            if inst is None:
                raise InstanceLaunchError(
                    f"Instance {iid} disappeared while waiting for RUNNING"
                )
            state = inst.get("InstanceState", "")
            if state in TERMINAL_BAD_STATES:
                raise InstanceLaunchError(
                    f"Instance {iid} entered terminal/failed state {state}"
                )
            if state != "RUNNING":
                all_running = False
            records.append(_extract_instance_record(inst))
        if all_running:
            return records
        if monotonic_fn() >= deadline:
            pending = [r["id"] for r in records if r["state"] != "RUNNING"]
            raise TimeoutError(
                f"Timed out after {timeout_s}s waiting for instances RUNNING: {pending}"
            )
        sleep_fn(poll_s)


def audit_resources(
    client,
    region,
    *,
    batch_id=None,
    instance_ids=(),
):
    """Read-only billing leak check across CVM, VPC EIPs, and CBS disks."""
    tag_key = "ares-batch" if batch_id else "managed-by"
    tag_val = batch_id if batch_id else MANAGED_BY_TAG
    id_set = set(instance_ids or ())

    # 1. CVM instances
    raw_by_tag = _describe_instances_by_tag(client, region, tag_key, tag_val)
    seen_inst = {}
    for inst in raw_by_tag:
        iid = inst.get("InstanceId")
        if iid:
            seen_inst[iid] = inst
    if instance_ids:
        for inst in _describe_instances_by_ids(client, region, list(dict.fromkeys(instance_ids))):
            iid = inst.get("InstanceId")
            if iid:
                seen_inst[iid] = inst
    remaining_instances = [
        _extract_instance_record(inst)
        for inst in seen_inst.values()
        if inst.get("InstanceState") != "TERMINATED"
    ]

    # 2. VPC EIPs
    eip_resp = client.call(
        "vpc",
        "DescribeAddresses",
        {"Filters": [{"Name": f"tag:{tag_key}", "Values": [tag_val]}], "Limit": 100},
        region,
    )
    leaked_eips = []
    for addr in eip_resp.get("AddressSet") or []:
        aid = addr.get("AddressId")
        if not aid:
            continue
        tags = {t.get("Key"): t.get("Value") for t in (addr.get("Tags") or []) if isinstance(t, dict)}
        matches_tag = tags.get(tag_key) == tag_val or not tags
        matches_inst = addr.get("InstanceId") in id_set if id_set else False
        unassociated = addr.get("AddressStatus") == "UNBIND"
        if matches_tag or matches_inst or unassociated:
            leaked_eips.append(aid)

    # 3. CBS Disks
    cbs_resp = client.call(
        "cbs",
        "DescribeDisks",
        {"Filters": [{"Name": f"tag:{tag_key}", "Values": [tag_val]}], "Limit": 100},
        region,
    )
    leaked_disks = []
    for disk in cbs_resp.get("DiskSet") or []:
        did = disk.get("DiskId")
        if not did:
            continue
        state = disk.get("DiskState", "")
        if state not in {"TERMINATING", "DESTROYED"}:
            leaked_disks.append(did)

    remaining_ids = [r["id"] for r in remaining_instances]
    clean = not remaining_ids and not leaked_eips and not leaked_disks
    return {
        "batch_id": batch_id,
        "region": region,
        "remaining_instances": remaining_ids,
        "remaining_instance_details": remaining_instances,
        "leaked_eips": sorted(dict.fromkeys(leaked_eips)),
        "leaked_disks": sorted(dict.fromkeys(leaked_disks)),
        "clean": clean,
    }


def terminate_and_audit(
    client,
    region,
    instance_ids,
    batch_id,
    timeout_s=300,
    poll_s=5,
    *,
    sleep_fn=time.sleep,
    monotonic_fn=time.monotonic,
):
    """Terminate all POSTPAID_BY_HOUR instances, wait until gone, and audit leaks."""
    unique_ids = list(dict.fromkeys(i for i in (instance_ids or []) if i))
    if not unique_ids and batch_id:
        tagged = _describe_instances_by_tag(client, region, "ares-batch", batch_id)
        unique_ids = [
            inst["InstanceId"]
            for inst in tagged
            if inst.get("InstanceId") and inst.get("InstanceState") != "TERMINATED"
        ]

    for chunk in _chunks(unique_ids):
        client.call("cvm", "TerminateInstances", {"InstanceIds": chunk}, region)

    deadline = monotonic_fn() + timeout_s
    while unique_ids or batch_id:
        by_id = {}
        if unique_ids:
            for inst in _describe_instances_by_ids(client, region, unique_ids):
                if inst.get("InstanceId"):
                    by_id[inst["InstanceId"]] = inst
        if batch_id:
            for inst in _describe_instances_by_tag(client, region, "ares-batch", batch_id):
                if inst.get("InstanceId"):
                    by_id[inst["InstanceId"]] = inst
        alive = [
            inst["InstanceId"]
            for inst in by_id.values()
            if inst.get("InstanceState") != "TERMINATED"
        ]
        if not alive or monotonic_fn() >= deadline:
            break
        sleep_fn(poll_s)

    audit = audit_resources(
        client, region, batch_id=batch_id, instance_ids=unique_ids
    )
    return {
        "terminated": unique_ids,
        "remaining_instances": audit["remaining_instances"],
        "leaked_eips": audit["leaked_eips"],
        "leaked_disks": audit["leaked_disks"],
        "clean": audit["clean"],
    }


def shard_design(design_doc, n_shards):
    """Split an ablation.py design JSON into n_shards non-overlapping shards."""
    _check(isinstance(design_doc, dict), "design_doc must be a JSON object")
    _check(isinstance(n_shards, int) and n_shards >= 1, "n_shards must be >= 1")
    pairs = design_doc.get("pairs")
    _check(isinstance(pairs, list), "design_doc missing pairs list")

    shards = []
    for idx in range(n_shards):
        shard_pairs = [dict(p) for p in pairs[idx::n_shards]]
        shards.append({
            "schema": design_doc.get("schema", 1),
            "shard_index": idx,
            "n_shards": n_shards,
            "seed": design_doc.get("seed"),
            "prob": design_doc.get("prob"),
            "n_pairs": len(shard_pairs),
            "total_pairs": len(pairs),
            "all_modules": list(design_doc.get("all_modules", [])),
            "active_modules": list(design_doc.get("active_modules", [])),
            "skipped_zero_trigger": dict(design_doc.get("skipped_zero_trigger", {})),
            "deps": dict(design_doc.get("deps", {})),
            "pairs": shard_pairs,
        })
    return shards


def sha256_file(path):
    h = hashlib.sha256()
    with Path(path).open("rb") as f:
        while True:
            chunk = f.read(1 << 16)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def write_shard_manifest(shard_dir, shard_index, pair_ids, files=("trials.jsonl",)):
    """Create manifest.json recording SHA-256 digests of shard output files."""
    sdir = Path(shard_dir)
    digests = {}
    for rel in files:
        target = (sdir / rel).resolve()
        _check(target.is_relative_to(sdir.resolve()), f"invalid relative path: {rel}")
        _check(target.is_file(), f"missing file for manifest: {target}")
        digests[rel] = sha256_file(target)
    manifest = {
        "schema": 1,
        "shard_index": shard_index,
        "pair_ids": sorted(int(pid) for pid in pair_ids),
        "files": digests,
    }
    _atomic_write_json(sdir / "manifest.json", manifest)
    return manifest


def _load_trials_jsonl(path):
    trials = []
    with Path(path).open("r", encoding="utf-8-sig") as f:
        for line in f:
            s = line.strip()
            if s:
                trials.append(json.loads(s))
    return trials


def verify_shard_manifest(shard_dir, expected_pairs):
    """Verify shard manifest SHA-256 digests and completeness of expected pair_ids."""
    sdir = Path(shard_dir).resolve()
    manifest_path = sdir / "manifest.json"
    if not manifest_path.is_file():
        raise VerificationError(f"missing manifest.json in {sdir}")
    manifest = _read_json(manifest_path)
    if not isinstance(manifest, dict) or not isinstance(manifest.get("files"), dict):
        raise VerificationError(f"malformed manifest.json in {sdir}")
    files_map = manifest["files"]
    if "trials.jsonl" not in files_map:
        raise VerificationError(f"manifest.json missing trials.jsonl entry in {sdir}")

    verified_files = {}
    for rel, expected_digest in files_map.items():
        if not isinstance(rel, str) or not isinstance(expected_digest, str):
            raise VerificationError(f"invalid manifest file entry: {rel!r}")
        target = (sdir / rel).resolve()
        if not target.is_relative_to(sdir) or target == sdir:
            raise VerificationError(f"manifest path escapes shard dir: {rel}")
        if not target.is_file():
            raise VerificationError(f"manifest target missing: {rel}")
        actual_digest = sha256_file(target)
        if actual_digest != expected_digest.lower():
            raise VerificationError(
                f"SHA-256 mismatch for {rel}: expected {expected_digest}, got {actual_digest}"
            )
        verified_files[rel] = actual_digest

    expected_ids = [
        p["pair_id"] if isinstance(p, dict) else int(p) for p in expected_pairs
    ]
    trials = _load_trials_jsonl(sdir / "trials.jsonl")
    seen_ids = []
    seen_set = set()
    for row in trials:
        if not isinstance(row, dict) or "pair_id" not in row:
            raise VerificationError(f"trial row missing pair_id in {sdir}")
        pid = int(row["pair_id"])
        if pid in seen_set:
            raise VerificationError(f"duplicate pair_id {pid} in {sdir}")
        seen_set.add(pid)
        seen_ids.append(pid)

    expected_set = set(expected_ids)
    if len(expected_set) != len(expected_ids):
        raise VerificationError("duplicate pair_id in expected_pairs")
    missing = sorted(expected_set - seen_set)
    extra = sorted(seen_set - expected_set)
    if missing or extra:
        raise VerificationError(
            f"pair_id mismatch in {sdir}: missing={missing}, unexpected={extra}"
        )

    return {
        "shard_dir": str(sdir),
        "pair_ids": sorted(seen_ids),
        "files": verified_files,
        "trials": trials,
    }


def merge_shard_trials(shard_trial_lists):
    """Merge verified shard trial lists into a single pair_id-ordered list."""
    merged = []
    seen_ids = set()
    for item in shard_trial_lists:
        rows = item["trials"] if isinstance(item, dict) and "trials" in item else item
        for row in rows:
            if not isinstance(row, dict) or "pair_id" not in row:
                raise VerificationError("merged trial missing pair_id")
            pid = int(row["pair_id"])
            if pid in seen_ids:
                raise VerificationError(f"duplicate pair_id {pid} across shards")
            seen_ids.add(pid)
            merged.append(row)
    merged.sort(key=lambda r: int(r["pair_id"]))
    return merged


def _ssh_base_args(ssh_key=None):
    args = [
        "-o", "BatchMode=yes",
        "-o", "StrictHostKeyChecking=accept-new",
        "-o", "ConnectTimeout=10",
    ]
    if ssh_key:
        args.extend(["-i", str(ssh_key)])
    return args


def _wait_ssh_ready(host, ssh_user, ssh_key=None, timeout_s=300, poll_s=5):
    deadline = time.monotonic() + timeout_s
    target = f"{ssh_user}@{host}"
    cmd = ["ssh", *_ssh_base_args(ssh_key), target, "true"]
    while True:
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if proc.returncode == 0:
            return
        if time.monotonic() >= deadline:
            raise TimeoutError(f"SSH not ready on {target} after {timeout_s}s")
        time.sleep(poll_s)


def _shell_path(path_str):
    """Format a remote path for sh/bash, expanding leading ~ to $HOME safely."""
    s = str(path_str)
    if s == "~":
        return "$HOME"
    if s.startswith("~/"):
        rest = s[2:]
        return f"$HOME/{shlex.quote(rest)}" if rest else "$HOME"
    return shlex.quote(s)


def _remote_join(base, *parts):
    b = str(base).rstrip("/") or ("/" if str(base).startswith("/") else "")
    joined = "/".join([b, *(str(p).strip("/") for p in parts if str(p).strip("/"))])
    return joined if joined else "/"


def run_shard_ssh(
    shard_index,
    shard_doc,
    instance,
    local_shard_dir,
    *,
    ssh_user=DEFAULT_SSH_USER,
    ssh_key=None,
    jobs=DEFAULT_JOBS,
    remote_repo="~/ra-arena",
    remote_args="",
):
    """Upload shard design over SCP, execute ablation.py over SSH, download & check."""
    host = instance.get("public_ip") or instance.get("private_ip")
    if not host:
        raise CloudCvmError(f"Instance {instance.get('id')} has no reachable IP")
    local_dir = Path(local_shard_dir)
    local_dir.mkdir(parents=True, exist_ok=True)
    design_local = local_dir / "design_shard.json"
    _atomic_write_json(design_local, shard_doc)

    _wait_ssh_ready(host, ssh_user, ssh_key=ssh_key)
    target = f"{ssh_user}@{host}"
    base = _ssh_base_args(ssh_key)
    remote_work = f"/tmp/ares-shard-{shard_index}"
    remote_design = f"{remote_work}/design_shard.json"
    run_tag = f"{int(time.time())}-{uuid.uuid4().hex[:8]}"
    remote_runs_dir = _remote_join(remote_repo, "runs")
    remote_out = _remote_join(remote_runs_dir, f"cvm-shard-{shard_index}-{run_tag}")
    remote_ares_dir = _remote_join(remote_repo, "sparring/rust/ares")

    prep_cmd = [
        "ssh", *base, target,
        f"mkdir -p {_shell_path(remote_work)} {_shell_path(remote_runs_dir)}",
    ]
    subprocess.run(prep_cmd, check=True)
    subprocess.run(
        ["scp", *base, str(design_local), f"{target}:{remote_design}"],
        check=True,
    )

    extra = f" {remote_args.strip()}" if remote_args and remote_args.strip() else ""
    remote_script = (
        f"set -euo pipefail; "
        f"cd {_shell_path(remote_ares_dir)}; "
        f"ARES_JOBS={int(jobs)} python3 -B research/verification/ablation.py run "
        f"--design {_shell_path(remote_design)} "
        f"--out {_shell_path(remote_out)} "
        f"--jobs {int(jobs)} "
        f"--allow-training{extra}; "
        f"python3 -B -c \"import hashlib, json, pathlib, sys; "
        f"d = pathlib.Path(sys.argv[1]); "
        f"raw = (d / 'trials.jsonl').read_bytes(); "
        f"files = {{'trials.jsonl': hashlib.sha256(raw).hexdigest()}}; "
        f"rep = d / 'report.json'; "
        f"files.update({{'report.json': hashlib.sha256(rep.read_bytes()).hexdigest()}}) if rep.is_file() else None; "
        f"pids = sorted(int(json.loads(l)['pair_id']) for l in raw.decode('utf-8').splitlines() if l.strip()); "
        f"m = {{'schema': 1, 'shard_index': {int(shard_index)}, 'pair_ids': pids, 'files': files}}; "
        f"(d / 'manifest.json').write_text(json.dumps(m, indent=2), encoding='utf-8')\" "
        f"{_shell_path(remote_out)}"
    )
    subprocess.run(["ssh", *base, target, remote_script], check=True)

    subprocess.run(
        [
            "scp", *base,
            f"{target}:{remote_out}/trials.jsonl",
            f"{target}:{remote_out}/report.json",
            f"{target}:{remote_out}/manifest.json",
            str(local_dir) + "/",
        ],
        check=True,
    )
    return local_dir


def run_batch(
    *,
    client,
    batch_id,
    design_doc,
    out_dir,
    region=DEFAULT_REGION,
    zone=DEFAULT_ZONE,
    instance_type=DEFAULT_INSTANCE_TYPE,
    image_id=DEFAULT_IMAGE_ID,
    count=1,
    system_disk_type=DEFAULT_SYSTEM_DISK_TYPE,
    system_disk_size=DEFAULT_SYSTEM_DISK_SIZE,
    data_disk_gb=DEFAULT_DATA_DISK_GB,
    data_disk_type=DEFAULT_DATA_DISK_TYPE,
    vpc_id=None,
    subnet_id=None,
    security_group_ids=None,
    bandwidth_mbps=0,
    key_ids=None,
    max_hourly_cny=None,
    wait_timeout_s=600,
    terminate_timeout_s=300,
    poll_s=5,
    keep_on_error=False,
    allow_training=False,
    exec_shard_fn=None,
    ssh_user=DEFAULT_SSH_USER,
    ssh_key=None,
    jobs=DEFAULT_JOBS,
    remote_repo="~/ra-arena",
    remote_args="",
    sleep_fn=time.sleep,
    monotonic_fn=time.monotonic,
):
    """Execute full SA3 on-demand batch lifecycle with guaranteed termination."""
    _check(allow_training, "require --allow-training before provisioning cloud runs")
    out_path = Path(out_dir)
    state_path = out_path / "cvm_state.json"
    _check(not state_path.exists(), f"cvm_state.json already exists: {state_path}")

    shards = shard_design(design_doc, count)
    token = client_token_for_batch(batch_id)
    payload = build_instance_payload(
        batch_id=batch_id,
        zone=zone,
        instance_type=instance_type,
        image_id=image_id,
        count=count,
        system_disk_type=system_disk_type,
        system_disk_size=system_disk_size,
        data_disk_gb=data_disk_gb,
        data_disk_type=data_disk_type,
        charge_type=CHARGE_TYPE,
        vpc_id=vpc_id,
        subnet_id=subnet_id,
        security_group_ids=security_group_ids,
        bandwidth_mbps=bandwidth_mbps,
        key_ids=key_ids,
        include_client_token=True,
    )

    state = {
        "schema": 1,
        "batch_id": batch_id,
        "client_token": token,
        "region": region,
        "zone": zone,
        "instance_type": instance_type,
        "charge_type": CHARGE_TYPE,
        "count": count,
        "tags": batch_tags(batch_id),
        "inquiry": None,
        "instance_ids": [],
        "instances": [],
        "phase": "init",
        "shards": [
            {"shard_index": s["shard_index"], "n_pairs": s["n_pairs"], "status": "pending"}
            for s in shards
        ],
        "audit": None,
    }
    init_batch_state(state_path, state)

    inquiry = inquire_price(
        client, region, payload, count=count, max_hourly_cny=max_hourly_cny
    )
    state["inquiry"] = inquiry
    state["phase"] = "inquired"
    _atomic_write_json(state_path, state)

    instance_ids = []
    failed = False
    try:
        run_resp = client.call("cvm", "RunInstances", payload, region)
        instance_ids = list(run_resp.get("InstanceIdSet") or [])
        _check(len(instance_ids) == count, f"expected {count} instances, got {instance_ids}")
        state["instance_ids"] = instance_ids
        state["phase"] = "creating"
        _atomic_write_json(state_path, state)

        instances = wait_running(
            client,
            region,
            instance_ids,
            timeout_s=wait_timeout_s,
            poll_s=poll_s,
            sleep_fn=sleep_fn,
            monotonic_fn=monotonic_fn,
        )
        state["instances"] = instances
        state["phase"] = "running"
        _atomic_write_json(state_path, state)

        shard_dirs = []
        with ThreadPoolExecutor(max_workers=len(instances)) as pool:
            futures = {}
            for shard, inst in zip(shards, instances):
                idx = shard["shard_index"]
                sdir = out_path / f"shard-{idx:02d}"
                sdir.mkdir(parents=True, exist_ok=True)
                if exec_shard_fn is not None:
                    fut = pool.submit(exec_shard_fn, idx, shard, inst, sdir)
                else:
                    fut = pool.submit(
                        run_shard_ssh,
                        idx,
                        shard,
                        inst,
                        sdir,
                        ssh_user=ssh_user,
                        ssh_key=ssh_key,
                        jobs=jobs,
                        remote_repo=remote_repo,
                        remote_args=remote_args,
                    )
                futures[fut] = (idx, shard, sdir)

            verified_by_idx = {}
            for fut in as_completed(futures):
                idx, shard, sdir = futures[fut]
                res_dir = Path(fut.result() or sdir)
                verified = verify_shard_manifest(res_dir, shard["pairs"])
                verified_by_idx[idx] = verified
                state["shards"][idx]["status"] = "verified"
                _atomic_write_json(state_path, state)
                shard_dirs.append(res_dir)

        ordered_verified = [verified_by_idx[i] for i in range(len(shards))]
        merged_trials = merge_shard_trials(ordered_verified)
        merged_path = out_path / "trials.jsonl"
        with merged_path.open("w", encoding="utf-8") as f:
            for row in merged_trials:
                f.write(json.dumps(row, ensure_ascii=False) + "\n")
        merged_manifest = {
            "schema": 1,
            "batch_id": batch_id,
            "n_trials": len(merged_trials),
            "files": {"trials.jsonl": sha256_file(merged_path)},
        }
        _atomic_write_json(out_path / "manifest.json", merged_manifest)
        state["phase"] = "verified"
        _atomic_write_json(state_path, state)
    except BaseException:
        failed = True
        if keep_on_error:
            state["phase"] = "error_kept"
            _atomic_write_json(state_path, state)
            print(
                f"ERROR occurred (--keep-on-error set). Clean up manually with:\n"
                f"  python -B research/verification/cloud_cvm.py terminate "
                f"--state {state_path} --execute",
                file=sys.stderr,
            )
        raise
    finally:
        if not (failed and keep_on_error):
            try:
                audit = terminate_and_audit(
                    client,
                    region,
                    instance_ids,
                    batch_id,
                    timeout_s=terminate_timeout_s,
                    poll_s=poll_s,
                    sleep_fn=sleep_fn,
                    monotonic_fn=monotonic_fn,
                )
                state["audit"] = audit
                state["phase"] = "terminated_after_error" if failed else "terminated"
                _atomic_write_json(state_path, state)
            except BaseException as cleanup_exc:
                if not failed:
                    raise
                print(
                    f"CRITICAL: cleanup failed during error unwind: {_redact(cleanup_exc)}",
                    file=sys.stderr,
                )

    return {
        "batch_id": batch_id,
        "state_file": str(state_path),
        "inquiry": inquiry,
        "instance_ids": instance_ids,
        "merged_trials": len(merged_trials),
        "audit": state["audit"],
        "clean": bool(state["audit"] and state["audit"]["clean"]),
    }


def _client_from_args(args, client=None):
    if client is not None:
        return client
    return make_client(getattr(args, "transport", "tc3"))


def _payload_from_args(args, *, include_client_token=True):
    return build_instance_payload(
        batch_id=args.batch,
        zone=args.zone,
        instance_type=args.instance_type,
        image_id=args.image_id,
        count=args.count,
        system_disk_type=args.system_disk_type,
        system_disk_size=args.system_disk_size,
        data_disk_gb=args.data_disk_gb,
        data_disk_type=args.data_disk_type,
        charge_type=CHARGE_TYPE,
        vpc_id=args.vpc_id,
        subnet_id=args.subnet_id,
        security_group_ids=args.security_group_id,
        bandwidth_mbps=args.bandwidth_mbps,
        key_ids=args.key_id,
        include_client_token=include_client_token,
    )


def cmd_inquiry(args, *, client=None):
    payload = _payload_from_args(args, include_client_token=False)
    if not args.execute:
        print(json.dumps({
            "dry_run": True,
            "action": "InquiryPriceRunInstances",
            "region": args.region,
            "max_hourly_cny": args.max_hourly_cny,
            "payload": payload,
        }, ensure_ascii=False, indent=2))
        return 0
    cli = _client_from_args(args, client)
    summary = inquire_price(
        cli,
        args.region,
        payload,
        count=args.count,
        max_hourly_cny=args.max_hourly_cny,
    )
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0


def cmd_plan_shards(args):
    design_doc = _read_json(args.design)
    shards = shard_design(design_doc, args.shards)
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    written = []
    for shard in shards:
        path = out_dir / f"shard-{shard['shard_index']:02d}.json"
        _atomic_write_json(path, shard)
        written.append({
            "shard_index": shard["shard_index"],
            "n_pairs": shard["n_pairs"],
            "path": str(path),
        })
    print(json.dumps({
        "design": str(args.design),
        "n_shards": len(shards),
        "total_pairs": len(design_doc.get("pairs", [])),
        "shards": written,
    }, ensure_ascii=False, indent=2))
    return 0


def cmd_run(args, *, client=None, exec_shard_fn=None):
    design_doc = _read_json(args.design)
    out_dir = Path(args.out) if args.out else (ROOT / "runs" / args.batch)
    if not args.execute:
        payload = _payload_from_args(args, include_client_token=True)
        shards = shard_design(design_doc, args.count)
        print(json.dumps({
            "dry_run": True,
            "batch_id": args.batch,
            "region": args.region,
            "out_dir": str(out_dir),
            "max_hourly_cny": args.max_hourly_cny,
            "payload": payload,
            "shards": [
                {"shard_index": s["shard_index"], "n_pairs": s["n_pairs"]}
                for s in shards
            ],
        }, ensure_ascii=False, indent=2))
        return 0

    cli = _client_from_args(args, client)
    result = run_batch(
        client=cli,
        batch_id=args.batch,
        design_doc=design_doc,
        out_dir=out_dir,
        region=args.region,
        zone=args.zone,
        instance_type=args.instance_type,
        image_id=args.image_id,
        count=args.count,
        system_disk_type=args.system_disk_type,
        system_disk_size=args.system_disk_size,
        data_disk_gb=args.data_disk_gb,
        data_disk_type=args.data_disk_type,
        vpc_id=args.vpc_id,
        subnet_id=args.subnet_id,
        security_group_ids=args.security_group_id,
        bandwidth_mbps=args.bandwidth_mbps,
        key_ids=args.key_id,
        max_hourly_cny=args.max_hourly_cny,
        wait_timeout_s=args.wait_timeout,
        terminate_timeout_s=args.terminate_timeout,
        poll_s=args.poll_interval,
        keep_on_error=args.keep_on_error,
        allow_training=args.allow_training,
        exec_shard_fn=exec_shard_fn,
        ssh_user=args.ssh_user,
        ssh_key=args.ssh_key,
        jobs=args.jobs,
        remote_repo=args.remote_repo,
        remote_args=args.remote_args,
    )
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result["clean"] else 2


def cmd_terminate(args, *, client=None):
    state = _read_json(args.state) if args.state else None
    batch_id = args.batch or (state.get("batch_id") if state else None)
    region = args.region or (state.get("region") if state else DEFAULT_REGION)
    instance_ids = list(state.get("instance_ids") or []) if state else []
    _check(bool(batch_id or instance_ids), "provide --state FILE or --batch ID")

    if not args.execute:
        print(json.dumps({
            "dry_run": True,
            "action": "TerminateInstances+Audit",
            "batch_id": batch_id,
            "region": region,
            "instance_ids": instance_ids,
        }, ensure_ascii=False, indent=2))
        return 0

    cli = _client_from_args(args, client)
    audit = terminate_and_audit(
        cli,
        region,
        instance_ids,
        batch_id,
        timeout_s=args.terminate_timeout,
        poll_s=args.poll_interval,
    )
    if state is not None and args.state:
        state["audit"] = audit
        state["phase"] = "terminated"
        _atomic_write_json(args.state, state)
    print(json.dumps(audit, ensure_ascii=False, indent=2))
    return 0 if audit["clean"] else 2


def cmd_audit(args, *, client=None):
    cli = _client_from_args(args, client)
    report = audit_resources(cli, args.region, batch_id=args.batch)
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return 0 if report["clean"] else 2


def _add_instance_args(parser):
    parser.add_argument("--batch", required=True, help="Batch identifier for ClientToken and tags")
    parser.add_argument("--region", default=DEFAULT_REGION)
    parser.add_argument("--zone", default=DEFAULT_ZONE)
    parser.add_argument("--instance-type", default=DEFAULT_INSTANCE_TYPE)
    parser.add_argument("--image-id", default=DEFAULT_IMAGE_ID)
    parser.add_argument("--count", type=int, default=1)
    parser.add_argument("--system-disk-type", default=DEFAULT_SYSTEM_DISK_TYPE)
    parser.add_argument("--system-disk-size", type=int, default=DEFAULT_SYSTEM_DISK_SIZE)
    parser.add_argument("--data-disk-gb", type=int, default=DEFAULT_DATA_DISK_GB)
    parser.add_argument("--data-disk-type", default=DEFAULT_DATA_DISK_TYPE)
    parser.add_argument("--vpc-id")
    parser.add_argument("--subnet-id")
    parser.add_argument("--security-group-id", action="append")
    parser.add_argument("--bandwidth-mbps", type=int, default=0)
    parser.add_argument("--key-id", action="append")
    parser.add_argument("--max-hourly-cny", type=float)
    parser.add_argument("--transport", choices=("tc3", "tccli"), default="tc3")
    parser.add_argument("--execute", action="store_true")


def build_parser():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    inq = sub.add_parser("inquiry", help="Inquire CVM hourly pricing and check budget")
    _add_instance_args(inq)

    ps = sub.add_parser("plan-shards", help="Split ablation design JSON into K shard files")
    ps.add_argument("--design", type=Path, required=True)
    ps.add_argument("--shards", type=int, required=True)
    ps.add_argument("--out", type=Path, required=True)

    run = sub.add_parser("run", help="Provision SA3 instances, run shards, verify, terminate & audit")
    _add_instance_args(run)
    run.add_argument("--design", type=Path, required=True)
    run.add_argument("--out", type=Path)
    run.add_argument("--allow-training", action="store_true")
    run.add_argument("--keep-on-error", action="store_true")
    run.add_argument("--wait-timeout", type=int, default=600)
    run.add_argument("--terminate-timeout", type=int, default=300)
    run.add_argument("--poll-interval", type=int, default=5)
    run.add_argument("--ssh-user", default=DEFAULT_SSH_USER)
    run.add_argument("--ssh-key", type=Path)
    run.add_argument("--jobs", type=int, default=DEFAULT_JOBS)
    run.add_argument("--remote-repo", default="~/ra-arena")
    run.add_argument("--remote-args", default="")

    term = sub.add_parser("terminate", help="Terminate batch instances and run leak audit")
    term.add_argument("--state", type=Path)
    term.add_argument("--batch")
    term.add_argument("--region", default=DEFAULT_REGION)
    term.add_argument("--terminate-timeout", type=int, default=300)
    term.add_argument("--poll-interval", type=int, default=5)
    term.add_argument("--transport", choices=("tc3", "tccli"), default="tc3")
    term.add_argument("--execute", action="store_true")

    aud = sub.add_parser("audit", help="Read-only billing leak check for instances, EIPs, and disks")
    aud.add_argument("--batch")
    aud.add_argument("--region", default=DEFAULT_REGION)
    aud.add_argument("--transport", choices=("tc3", "tccli"), default="tc3")

    return p


def main(argv=None, *, client=None, exec_shard_fn=None):
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.cmd == "inquiry":
        return cmd_inquiry(args, client=client)
    if args.cmd == "plan-shards":
        return cmd_plan_shards(args)
    if args.cmd == "run":
        return cmd_run(args, client=client, exec_shard_fn=exec_shard_fn)
    if args.cmd == "terminate":
        return cmd_terminate(args, client=client)
    if args.cmd == "audit":
        return cmd_audit(args, client=client)
    raise ValueError(f"unknown command: {args.cmd}")


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (CloudCvmError, ValueError, OSError, KeyError, TypeError) as err:
        sys.exit(f"cloud_cvm failed: {_redact(err)}")
