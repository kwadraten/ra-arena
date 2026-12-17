"""Comprehensive synthetic deterministic unit tests for cloud_cvm.py."""
import contextlib
import hashlib
import hmac
import io
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import ablation
import cloud_cvm


def _make_design(n_pairs=50):
    modules = ["fronts", "kiting", "scouting", "economy", "armor_line"]
    deps = {"fronts": ["armor_line"]}
    div = {
        "schema": 1,
        "games": 4,
        "variants": {
            "fronts": {"games": 4, "diverged": 3, "fraction": 0.75},
            "kiting": {"games": 4, "diverged": 2, "fraction": 0.50},
            "scouting": {"games": 4, "diverged": 0, "fraction": 0.0},
            "economy": {"games": 4, "diverged": 4, "fraction": 1.0},
            "armor_line": {"games": 4, "diverged": 2, "fraction": 0.50},
        },
    }
    return ablation.build_design(
        modules, n_pairs, seed=123, prob=0.3, deps=deps, diverge_summary=div
    )


class FakeCloudClient:
    """In-memory deterministic fake for Tencent Cloud CVM/VPC/CBS APIs."""

    def __init__(
        self,
        *,
        unit_price_discount=7.5,
        unit_price=10.0,
        bandwidth_unit_price=None,
        include_discount=True,
        launch_states=None,
        residual_eips=None,
        residual_disks=None,
        residual_instances_after_terminate=None,
    ):
        self.calls = []
        self.unit_price_discount = unit_price_discount
        self.unit_price = unit_price
        self.bandwidth_unit_price = bandwidth_unit_price
        self.include_discount = include_discount
        self.launch_states = launch_states
        self.residual_eips = list(residual_eips or [])
        self.residual_disks = list(residual_disks or [])
        self.residual_instances_after_terminate = list(
            residual_instances_after_terminate or []
        )
        self.instances = {}
        self._describe_polls = 0
        self._next_idx = 1

    def call(self, service, action, params=None, region=cloud_cvm.DEFAULT_REGION):
        self.calls.append((service, action, dict(params or {}), region))

        if service == "cvm" and action == "InquiryPriceRunInstances":
            inst_price = {"UnitPrice": self.unit_price}
            if self.include_discount:
                inst_price["UnitPriceDiscount"] = self.unit_price_discount
            price = {"InstancePrice": inst_price}
            if self.bandwidth_unit_price is not None:
                price["BandwidthPrice"] = {"UnitPriceDiscount": self.bandwidth_unit_price}
            return {"Price": price, "RequestId": "req-inq-1"}

        if service == "cvm" and action == "RunInstances":
            count = int((params or {}).get("InstanceCount", 1))
            created = []
            for _ in range(count):
                iid = f"ins-fake-{self._next_idx:04d}"
                self._next_idx += 1
                self.instances[iid] = {
                    "InstanceId": iid,
                    "InstanceState": "PENDING",
                    "PublicIpAddresses": [f"198.51.100.{self._next_idx}"],
                    "PrivateIpAddresses": [f"10.0.0.{self._next_idx}"],
                    "Placement": {"Zone": (params or {}).get("Placement", {}).get("Zone")},
                    "Tags": [
                        {"Key": "ares-batch", "Value": self._tag_value(params, "ares-batch")},
                        {"Key": "managed-by", "Value": cloud_cvm.MANAGED_BY_TAG},
                    ],
                }
                created.append(iid)
            return {"InstanceIdSet": created, "RequestId": "req-run-1"}

        if service == "cvm" and action == "DescribeInstances":
            self._describe_polls += 1
            p = params or {}
            req_ids = p.get("InstanceIds")
            filters = p.get("Filters") or []
            out = []
            if req_ids is not None:
                for iid in req_ids:
                    if iid in self.instances:
                        inst = dict(self.instances[iid])
                        if self.launch_states and iid in self.launch_states:
                            inst["InstanceState"] = self.launch_states[iid]
                        elif inst["InstanceState"] == "PENDING" and self._describe_polls >= 1:
                            inst["InstanceState"] = "RUNNING"
                            self.instances[iid]["InstanceState"] = "RUNNING"
                        out.append(inst)
            elif filters:
                tag_vals = {
                    f["Name"].split(":", 1)[1]: set(f["Values"])
                    for f in filters
                    if f.get("Name", "").startswith("tag:")
                }
                for inst in self.instances.values():
                    inst_tags = {t["Key"]: t["Value"] for t in inst.get("Tags", [])}
                    if all(inst_tags.get(k) in vs for k, vs in tag_vals.items()):
                        out.append(dict(inst))
            return {"InstanceSet": out, "TotalCount": len(out), "RequestId": "req-desc-1"}

        if service == "cvm" and action == "TerminateInstances":
            for iid in (params or {}).get("InstanceIds", []):
                if iid in self.residual_instances_after_terminate:
                    if iid in self.instances:
                        self.instances[iid]["InstanceState"] = "SHUTDOWN"
                else:
                    self.instances.pop(iid, None)
            return {"RequestId": "req-term-1"}

        if service == "vpc" and action == "DescribeAddresses":
            return {"AddressSet": list(self.residual_eips), "RequestId": "req-eip-1"}

        if service == "cbs" and action == "DescribeDisks":
            return {"DiskSet": list(self.residual_disks), "RequestId": "req-cbs-1"}

        raise AssertionError(f"unexpected API call: {service}:{action}")

    @staticmethod
    def _tag_value(params, key):
        for spec in (params or {}).get("TagSpecification", []):
            for t in spec.get("Tags", []):
                if t.get("Key") == key:
                    return t.get("Value")
        return ""


def _write_fake_shard(shard_idx, shard_doc, _inst, local_dir):
    sdir = Path(local_dir)
    sdir.mkdir(parents=True, exist_ok=True)
    trials_path = sdir / "trials.jsonl"
    with trials_path.open("w", encoding="utf-8") as f:
        for pair in shard_doc["pairs"]:
            row = {
                "pair_id": pair["pair_id"],
                "disabled": pair["disabled"],
                "delta": 0.25 if pair["pair_id"] % 2 == 0 else -0.5,
                "valid": True,
            }
            f.write(json.dumps(row) + "\n")
    cloud_cvm.write_shard_manifest(
        sdir,
        shard_idx,
        [p["pair_id"] for p in shard_doc["pairs"]],
        files=("trials.jsonl",),
    )
    return sdir


class Tc3SigningTests(unittest.TestCase):
    def test_tc3_sign_headers_deterministic_reference(self):
        sid = "AKID_TEST_SIGN_ID"
        skey = "SECRET_KEY_FOR_SIGN_UNIT_TEST"
        service = "cvm"
        host = "cvm.tencentcloudapi.com"
        action = "DescribeInstances"
        version = "2017-03-12"
        region = "ap-guangzhou"
        payload = '{"Limit":10}'
        ts = 1700000000

        h1 = cloud_cvm.tc3_sign_headers(
            sid, skey, service, host, action, version, region, payload, ts,
            token="TOK_ABC",
        )
        h2 = cloud_cvm.tc3_sign_headers(
            sid, skey, service, host, action, version, region, payload, ts,
            token="TOK_ABC",
        )
        self.assertEqual(h1, h2)

        # Independent TC3-HMAC-SHA256 verification (date for 1700000000 UTC = 2023-11-14)
        expected_date = "2023-11-14"
        expected_scope = f"{expected_date}/cvm/tc3_request"
        ct = "application/json; charset=utf-8"
        canon_req = (
            f"POST\n/\n\ncontent-type:{ct}\nhost:{host}\nx-tc-action:describeinstances\n\n"
            f"content-type;host;x-tc-action\n"
            f"{hashlib.sha256(payload.encode('utf-8')).hexdigest()}"
        )
        str_to_sign = (
            f"TC3-HMAC-SHA256\n{ts}\n{expected_scope}\n"
            f"{hashlib.sha256(canon_req.encode('utf-8')).hexdigest()}"
        )
        k_date = hmac.new(("TC3" + skey).encode("utf-8"), expected_date.encode("utf-8"), hashlib.sha256).digest()
        k_svc = hmac.new(k_date, b"cvm", hashlib.sha256).digest()
        k_sign = hmac.new(k_svc, b"tc3_request", hashlib.sha256).digest()
        expected_sig = hmac.new(k_sign, str_to_sign.encode("utf-8"), hashlib.sha256).hexdigest()

        auth = h1["Authorization"]
        self.assertTrue(auth.startswith(f"TC3-HMAC-SHA256 Credential={sid}/{expected_scope}, "))
        self.assertIn("SignedHeaders=content-type;host;x-tc-action", auth)
        self.assertIn(f"Signature={expected_sig}", auth)
        self.assertNotIn(skey, json.dumps(h1))
        self.assertEqual(h1["X-TC-Token"], "TOK_ABC")
        self.assertEqual(h1["X-TC-Region"], region)
        self.assertEqual(h1["X-TC-Action"], action)
        self.assertEqual(h1["X-TC-Timestamp"], str(ts))
        self.assertEqual(h1["X-TC-Version"], version)

    def test_tc3_client_reads_env_and_posts(self):
        captured = {}

        class FakeResp:
            def __enter__(self):
                return self

            def __exit__(self, *exc):
                return False

            def read(self):
                return json.dumps({"Response": {"InstanceSet": [], "RequestId": "r1"}}).encode("utf-8")

        def fake_urlopen(req, timeout=0):
            captured["url"] = req.full_url
            captured["headers"] = dict(req.header_items())
            captured["data"] = req.data.decode("utf-8")
            captured["timeout"] = timeout
            return FakeResp()

        env = {
            "TENCENTCLOUD_SECRET_ID": "SID_FROM_ENV_ONLY",
            "TENCENTCLOUD_SECRET_KEY": "SKEY_FROM_ENV_ONLY",
            "TENCENTCLOUD_TOKEN": "TOK_FROM_ENV_ONLY",
        }
        with patch.dict(os.environ, env, clear=False):
            client = cloud_cvm.Tc3Client(urlopen_fn=fake_urlopen)
            resp = client.call("cvm", "DescribeInstances", {"Limit": 5}, "ap-shanghai")

        self.assertEqual(resp["RequestId"], "r1")
        self.assertEqual(captured["url"], "https://cvm.tencentcloudapi.com/")
        self.assertIn("SID_FROM_ENV_ONLY", captured["headers"]["Authorization"])
        self.assertNotIn("SKEY_FROM_ENV_ONLY", json.dumps(captured))


class BudgetAndPayloadTests(unittest.TestCase):
    def test_budget_guard_aborts_before_run_instances(self):
        design = _make_design(12)
        client = FakeCloudClient(unit_price_discount=18.5, bandwidth_unit_price=1.5)
        with TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "batch-budget"
            with self.assertRaises(cloud_cvm.BudgetExceededError):
                cloud_cvm.run_batch(
                    client=client,
                    batch_id="batch-over-budget",
                    design_doc=design,
                    out_dir=out_dir,
                    count=2,
                    max_hourly_cny=35.0,  # (18.5 + 1.5) * 2 = 40.0 > 35.0
                    allow_training=True,
                    exec_shard_fn=_write_fake_shard,
                    sleep_fn=lambda _: None,
                )
        actions = [a for _, a, _, _ in client.calls]
        self.assertIn("InquiryPriceRunInstances", actions)
        self.assertNotIn("RunInstances", actions)
        self.assertNotIn("StopInstances", actions)

    def test_inquiry_fallback_to_unit_price(self):
        client = FakeCloudClient(unit_price=12.0, include_discount=False)
        payload = cloud_cvm.build_instance_payload(batch_id="b1", count=2)
        summary = cloud_cvm.inquire_price(client, "ap-guangzhou", payload, count=2, max_hourly_cny=25.0)
        self.assertEqual(summary["unit_hourly_cny"], 12.0)
        self.assertEqual(summary["total_hourly_cny"], 24.0)

    def test_payload_contract_tags_client_token_disk_and_no_stop(self):
        t1 = cloud_cvm.client_token_for_batch("ablation-2026-batch-A")
        t2 = cloud_cvm.client_token_for_batch("ablation-2026-batch-A")
        t3 = cloud_cvm.client_token_for_batch("ablation-2026-batch-B")
        self.assertEqual(t1, t2)
        self.assertNotEqual(t1, t3)
        self.assertLessEqual(len(t1), 64)
        self.assertTrue(t1.isascii())

        payload = cloud_cvm.build_instance_payload(
            batch_id="ablation-2026-batch-A",
            data_disk_gb=200,
            count=2,
        )
        self.assertEqual(payload["InstanceChargeType"], "POSTPAID_BY_HOUR")
        self.assertEqual(payload["InstanceType"], "SA3.16XLARGE128")
        self.assertEqual(payload["ClientToken"], t1)
        self.assertEqual(payload["SystemDisk"], {"DiskType": "CLOUD_PREMIUM", "DiskSize": 50})
        self.assertEqual(
            payload["DataDisks"],
            [{"DiskType": "CLOUD_PREMIUM", "DiskSize": 200, "DeleteWithInstance": True}],
        )
        by_res = {s["ResourceType"]: {t["Key"]: t["Value"] for t in s["Tags"]} for s in payload["TagSpecification"]}
        self.assertEqual(by_res, {"instance": {"ares-batch": "ablation-2026-batch-A", "managed-by": "ares-ablation"}})

        with self.assertRaises(ValueError):
            cloud_cvm.build_instance_payload(batch_id="bad", charge_type="PREPAID")
        with self.assertRaises(ValueError):
            cloud_cvm._validate_action("cvm", "StopInstances")


class LifecycleCleanupAndAuditTests(unittest.TestCase):
    def test_try_finally_terminates_on_mid_run_runtime_error(self):
        design = _make_design(16)
        client = FakeCloudClient(unit_price_discount=10.0)

        def boom(*_args, **_kwargs):
            raise RuntimeError("simulated ssh failure mid-run")

        with TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "batch-err"
            with self.assertRaises(RuntimeError):
                cloud_cvm.run_batch(
                    client=client,
                    batch_id="batch-err-1",
                    design_doc=design,
                    out_dir=out_dir,
                    count=2,
                    max_hourly_cny=50.0,
                    allow_training=True,
                    exec_shard_fn=boom,
                    sleep_fn=lambda _: None,
                )
            state = cloud_cvm.load_batch_state(out_dir / "cvm_state.json")

        actions = [a for _, a, _, _ in client.calls]
        self.assertIn("RunInstances", actions)
        self.assertIn("TerminateInstances", actions)
        self.assertIn("DescribeAddresses", actions)
        self.assertIn("DescribeDisks", actions)
        self.assertNotIn("StopInstances", actions)
        self.assertEqual(state["phase"], "terminated_after_error")
        self.assertEqual(len(state["audit"]["terminated"]), 2)
        self.assertTrue(state["audit"]["clean"])

    def test_try_finally_terminates_on_keyboard_interrupt(self):
        design = _make_design(8)
        client = FakeCloudClient(unit_price_discount=10.0)

        def interrupt(*_args, **_kwargs):
            raise KeyboardInterrupt()

        with TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "batch-kb"
            with self.assertRaises(KeyboardInterrupt):
                cloud_cvm.run_batch(
                    client=client,
                    batch_id="batch-kb-1",
                    design_doc=design,
                    out_dir=out_dir,
                    count=1,
                    allow_training=True,
                    exec_shard_fn=interrupt,
                    sleep_fn=lambda _: None,
                )
            state = cloud_cvm.load_batch_state(out_dir / "cvm_state.json")

        actions = [a for _, a, _, _ in client.calls]
        self.assertIn("TerminateInstances", actions)
        self.assertEqual(state["phase"], "terminated_after_error")

    def test_post_destroy_leak_audit_detects_eip_disk_and_instance(self):
        client = FakeCloudClient(
            residual_eips=[
                {
                    "AddressId": "eip-leak-99",
                    "AddressStatus": "UNBIND",
                    "Tags": [{"Key": "ares-batch", "Value": "batch-leak"}],
                }
            ],
            residual_disks=[
                {
                    "DiskId": "disk-leak-77",
                    "DiskState": "UNATTACHED",
                    "Tags": [{"Key": "ares-batch", "Value": "batch-leak"}],
                },
                {
                    "DiskId": "disk-deleting-01",
                    "DiskState": "TERMINATING",
                    "Tags": [{"Key": "ares-batch", "Value": "batch-leak"}],
                },
            ],
            residual_instances_after_terminate=["ins-fake-0001"],
        )
        client.instances["ins-fake-0001"] = {
            "InstanceId": "ins-fake-0001",
            "InstanceState": "RUNNING",
            "Tags": [{"Key": "ares-batch", "Value": "batch-leak"}],
        }
        audit = cloud_cvm.terminate_and_audit(
            client,
            "ap-guangzhou",
            ["ins-fake-0001"],
            "batch-leak",
            timeout_s=0,
            poll_s=0,
            sleep_fn=lambda _: None,
            monotonic_fn=lambda: 100.0,
        )
        self.assertFalse(audit["clean"])
        self.assertEqual(audit["remaining_instances"], ["ins-fake-0001"])
        self.assertEqual(audit["leaked_eips"], ["eip-leak-99"])
        self.assertEqual(audit["leaked_disks"], ["disk-leak-77"])

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = cloud_cvm.main(["audit", "--batch", "batch-leak"], client=client)
        self.assertEqual(rc, 2)
        parsed = json.loads(buf.getvalue())
        self.assertFalse(parsed["clean"])

    def test_wait_running_fails_fast_on_launch_failed(self):
        client = FakeCloudClient(launch_states={"ins-1": "LAUNCH_FAILED"})
        client.instances["ins-1"] = {"InstanceId": "ins-1", "InstanceState": "LAUNCH_FAILED"}
        with self.assertRaises(cloud_cvm.InstanceLaunchError):
            cloud_cvm.wait_running(client, "ap-guangzhou", ["ins-1"], sleep_fn=lambda _: None)


class SecretNonLeakageTests(unittest.TestCase):
    def test_secrets_never_appear_in_state_manifests_stdout_or_errors(self):
        fake_sid = "FAKE_SECRET_ID_XYZ_987654"
        fake_skey = "FAKE_SECRET_KEY_ABC_123456"
        fake_tok = "FAKE_TOKEN_MNO_555555"
        design = _make_design(10)
        client = FakeCloudClient(unit_price_discount=8.0)

        env = {
            "TENCENTCLOUD_SECRET_ID": fake_sid,
            "TENCENTCLOUD_SECRET_KEY": fake_skey,
            "TENCENTCLOUD_TOKEN": fake_tok,
        }
        with patch.dict(os.environ, env, clear=False), TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "batch-secret-check"
            stdout_buf = io.StringIO()
            stderr_buf = io.StringIO()
            with contextlib.redirect_stdout(stdout_buf), contextlib.redirect_stderr(stderr_buf):
                res = cloud_cvm.run_batch(
                    client=client,
                    batch_id="batch-sec",
                    design_doc=design,
                    out_dir=out_dir,
                    count=2,
                    max_hourly_cny=40.0,
                    allow_training=True,
                    exec_shard_fn=_write_fake_shard,
                    sleep_fn=lambda _: None,
                )
            self.assertTrue(res["clean"])
            for path in out_dir.rglob("*"):
                if path.is_file():
                    text = path.read_text(encoding="utf-8")
                    for secret in (fake_sid, fake_skey, fake_tok):
                        self.assertNotIn(secret, text, f"secret leaked in {path}")
            for stream_text in (stdout_buf.getvalue(), stderr_buf.getvalue()):
                for secret in (fake_sid, fake_skey, fake_tok):
                    self.assertNotIn(secret, stream_text)

            # Also verify _redact strips secrets from API error messages
            err_text = cloud_cvm._redact(f"error echoing {fake_sid} and {fake_skey}")
            self.assertNotIn(fake_sid, err_text)
            self.assertNotIn(fake_skey, err_text)


class ShardMergeAndVerificationTests(unittest.TestCase):
    def test_shard_50_pairs_across_4_shards_and_verify_checksums(self):
        design = _make_design(50)
        shards = cloud_cvm.shard_design(design, 4)
        self.assertEqual(len(shards), 4)
        self.assertEqual([s["n_pairs"] for s in shards], [13, 13, 12, 12])

        all_pair_ids = []
        for s in shards:
            self.assertEqual(s["active_modules"], design["active_modules"])
            self.assertEqual(s["skipped_zero_trigger"], design["skipped_zero_trigger"])
            self.assertEqual(s["deps"], design["deps"])
            all_pair_ids.extend(p["pair_id"] for p in s["pairs"])
        self.assertEqual(sorted(all_pair_ids), list(range(50)))

        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            verified_lists = []
            for s in shards:
                sdir = root / f"shard-{s['shard_index']:02d}"
                _write_fake_shard(s["shard_index"], s, {}, sdir)
                verified = cloud_cvm.verify_shard_manifest(sdir, s["pairs"])
                verified_lists.append(verified)

            merged = cloud_cvm.merge_shard_trials(verified_lists)
            self.assertEqual([t["pair_id"] for t in merged], list(range(50)))
            report = ablation.analyze_trials(
                merged,
                modules=design["active_modules"],
                deps=design["deps"],
                skipped_zero_trigger=design["skipped_zero_trigger"],
                bootstrap=20,
            )
            self.assertEqual(report["valid_pairs"], 50)

            # Corrupt checksum -> must fail
            bad_dir = root / "shard-00"
            trials_file = bad_dir / "trials.jsonl"
            trials_file.write_text(trials_file.read_text(encoding="utf-8") + "\n", encoding="utf-8")
            with self.assertRaises(cloud_cvm.VerificationError):
                cloud_cvm.verify_shard_manifest(bad_dir, shards[0]["pairs"])

            # Missing pair -> must fail
            s1_dir = root / "shard-01"
            lines = (s1_dir / "trials.jsonl").read_text(encoding="utf-8").splitlines()
            (s1_dir / "trials.jsonl").write_text("\n".join(lines[:-1]) + "\n", encoding="utf-8")
            cloud_cvm.write_shard_manifest(
                s1_dir, 1, [p["pair_id"] for p in shards[1]["pairs"][:-1]]
            )
            with self.assertRaises(cloud_cvm.VerificationError):
                cloud_cvm.verify_shard_manifest(s1_dir, shards[1]["pairs"])

            # Duplicate pair across shards -> merge must fail
            with self.assertRaises(cloud_cvm.VerificationError):
                cloud_cvm.merge_shard_trials([verified_lists[0], verified_lists[0]])


class DryRunAndCliTests(unittest.TestCase):
    def test_dry_run_guards_make_zero_mutating_calls(self):
        design = _make_design(8)
        client = FakeCloudClient()
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            design_path = root / "design.json"
            design_path.write_text(json.dumps(design), encoding="utf-8")
            out_dir = root / "dry-out"

            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = cloud_cvm.main(
                    [
                        "run",
                        "--batch", "dry-batch",
                        "--design", str(design_path),
                        "--out", str(out_dir),
                        "--count", "2",
                    ],
                    client=client,
                )
            self.assertEqual(rc, 0)
            self.assertEqual(client.calls, [])
            self.assertFalse((out_dir / "cvm_state.json").exists())
            parsed = json.loads(buf.getvalue())
            self.assertTrue(parsed["dry_run"])

            # --execute without --allow-training must fail before any API calls
            with self.assertRaises(ValueError):
                cloud_cvm.main(
                    [
                        "run",
                        "--batch", "dry-batch",
                        "--design", str(design_path),
                        "--out", str(out_dir),
                        "--execute",
                    ],
                    client=client,
                )
            self.assertEqual(client.calls, [])

            # inquiry dry-run makes zero calls
            buf2 = io.StringIO()
            with contextlib.redirect_stdout(buf2):
                rc2 = cloud_cvm.main(["inquiry", "--batch", "dry-batch"], client=client)
            self.assertEqual(rc2, 0)
            self.assertEqual(client.calls, [])

            # terminate dry-run makes zero calls
            buf3 = io.StringIO()
            with contextlib.redirect_stdout(buf3):
                rc3 = cloud_cvm.main(["terminate", "--batch", "dry-batch"], client=client)
            self.assertEqual(rc3, 0)
            self.assertEqual(client.calls, [])

    def test_cli_run_and_plan_shards_end_to_end(self):
        design = _make_design(12)
        client = FakeCloudClient(unit_price_discount=9.0)
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            design_path = root / "design.json"
            design_path.write_text(json.dumps(design), encoding="utf-8")
            shards_dir = root / "planned"
            run_out = root / "run-out"

            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc_plan = cloud_cvm.main([
                    "plan-shards",
                    "--design", str(design_path),
                    "--shards", "3",
                    "--out", str(shards_dir),
                ])
            self.assertEqual(rc_plan, 0)
            self.assertEqual(len(list(shards_dir.glob("shard-*.json"))), 3)

            buf2 = io.StringIO()
            with contextlib.redirect_stdout(buf2):
                rc_run = cloud_cvm.main(
                    [
                        "run",
                        "--batch", "cli-e2e-batch",
                        "--design", str(design_path),
                        "--out", str(run_out),
                        "--count", "2",
                        "--max-hourly-cny", "25.0",
                        "--execute",
                        "--allow-training",
                    ],
                    client=client,
                    exec_shard_fn=_write_fake_shard,
                )
            self.assertEqual(rc_run, 0)
            summary = json.loads(buf2.getvalue())
            self.assertTrue(summary["clean"])
            self.assertEqual(summary["merged_trials"], 12)
            self.assertTrue((run_out / "trials.jsonl").is_file())
            self.assertTrue((run_out / "cvm_state.json").is_file())

    def test_tccli_client_invokes_expected_command(self):
        seen = []

        def fake_runner(cmd, **_kwargs):
            seen.append(cmd)
            return subprocess.CompletedProcess(
                cmd,
                0,
                stdout=json.dumps({"Response": {"AddressSet": [], "RequestId": "cli-1"}}),
                stderr="",
            )

        cli = cloud_cvm.TccliClient(runner=fake_runner)
        resp = cli.call("vpc", "DescribeAddresses", {"Limit": 10}, "ap-guangzhou")
        self.assertEqual(resp["RequestId"], "cli-1")
        self.assertEqual(seen[0][:5], ["tccli", "vpc", "DescribeAddresses", "--region", "ap-guangzhou"])
        self.assertEqual(seen[0][5], "--cli-input-json")

    def test_shell_path_tilde_expansion(self):
        self.assertEqual(cloud_cvm._shell_path("~"), "$HOME")
        self.assertEqual(cloud_cvm._shell_path("~/ra-arena"), "$HOME/ra-arena")
        self.assertEqual(cloud_cvm._shell_path("~/my dir/ra-arena"), "$HOME/'my dir/ra-arena'")
        self.assertEqual(cloud_cvm._shell_path("/opt/ra-arena"), "/opt/ra-arena")

    def test_run_shard_ssh_uses_home_runs_out_and_explicit_jobs(self):
        design = _make_design(4)
        shard = cloud_cvm.shard_design(design, 2)[0]
        inst = {"id": "ins-1", "public_ip": "198.51.100.10"}
        cmds = []

        def fake_run(cmd, **kwargs):
            cmds.append(list(cmd))
            return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

        with TemporaryDirectory() as tmp, \
                patch.object(cloud_cvm.subprocess, "run", side_effect=fake_run):
            local_dir = Path(tmp) / "shard-00"
            cloud_cvm.run_shard_ssh(
                0,
                shard,
                inst,
                local_dir,
                ssh_user="ubuntu",
                jobs=16,
                remote_repo="~/ra-arena",
            )

        # cmds[0]: ssh true wait, cmds[1]: ssh mkdir, cmds[2]: scp design, cmds[3]: ssh run, cmds[4]: scp download
        self.assertEqual(cmds[0][-1], "true")
        mkdir_script = cmds[1][-1]
        self.assertIn("$HOME/ra-arena/runs", mkdir_script)
        self.assertNotIn("'~/ra-arena'", mkdir_script)

        run_script = cmds[3][-1]
        self.assertIn("cd $HOME/ra-arena/sparring/rust/ares;", run_script)
        self.assertNotIn("'~/ra-arena'", run_script)
        self.assertIn("ARES_JOBS=16", run_script)
        self.assertIn("--jobs 16", run_script)
        self.assertIn("--out $HOME/ra-arena/runs/cvm-shard-0-", run_script)
        self.assertNotIn("--out /tmp/", run_script)
        self.assertIn("sys.argv[1]", run_script)

        scp_download = cmds[4]
        self.assertEqual(scp_download[0], "scp")
        remote_srcs = [arg for arg in scp_download if arg.startswith("ubuntu@198.51.100.10:")]
        self.assertEqual(len(remote_srcs), 3)
        self.assertTrue(any(s.endswith("/trials.jsonl") and "~/ra-arena/runs/cvm-shard-0-" in s for s in remote_srcs))
        self.assertTrue(any(s.endswith("/report.json") and "~/ra-arena/runs/cvm-shard-0-" in s for s in remote_srcs))
        self.assertTrue(any(s.endswith("/manifest.json") and "~/ra-arena/runs/cvm-shard-0-" in s for s in remote_srcs))


if __name__ == "__main__":
    unittest.main()
