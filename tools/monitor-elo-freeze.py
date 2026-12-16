#!/usr/bin/env python3
"""Monitor an RA Arena Elo freeze job until publication and shutdown."""

import argparse
import base64
import contextlib
import datetime as dt
import json
import subprocess
import sys
import time


PROBE = r"""
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$o = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('__OPTIONS__')) | ConvertFrom-Json
$data = Join-Path $o.workRoot 'elo-data'
$watch = Join-Path $data $o.watchDir
$state = [IO.File]::ReadAllText((Join-Path $data 'state.json')) | ConvertFrom-Json
$job = [IO.File]::ReadAllText((Join-Path $watch 'progress.json')) | ConvertFrom-Json
$service = Get-Service -Name $o.service
$task = Get-ScheduledTask -TaskName $o.task
$snapshot = $null
if ($job.phase -eq 'complete') {
    $snapshot = [IO.File]::ReadAllText((Join-Path $data 'snapshots\latest.json')) |
        ConvertFrom-Json
}
$counts = @($state.bots.psobject.Properties | ForEach-Object {
    @{bot=$_.Name; matches=$_.Value.matches}
})
@{
    totalMatches = $state.totalMatches
    counts = $counts
    watch = $job
    service = $service.Status.ToString()
    task = $task.State.ToString()
    snapshotEpoch = $snapshot.epoch
    snapshotMatches = $snapshot.totalMatchCount
} | ConvertTo-Json -Compress -Depth 6
"""


def read_status(args):
    options = {
        "workRoot": args.work_root,
        "watchDir": args.watch_dir,
        "service": args.service,
        "task": args.task,
    }
    payload = base64.b64encode(json.dumps(options).encode("utf-8")).decode("ascii")
    script = PROBE.replace("__OPTIONS__", payload)
    command = base64.b64encode(script.encode("utf-16le")).decode("ascii")
    probe = ["powershell.exe", "-NoProfile", "-NonInteractive", "-EncodedCommand", command]
    if args.host:
        probe = ["ssh", "-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "--", args.host, *probe]
    result = subprocess.run(
        probe,
        capture_output=True,
        timeout=20,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    if result.returncode:
        detail = result.stderr.decode("utf-8", errors="replace").strip()
        raise RuntimeError(detail[-800:] or f"SSH exited with {result.returncode}")
    return json.loads(result.stdout.decode("utf-8-sig"))


def report(message, *, error=False):
    stamp = dt.datetime.now().astimezone().isoformat(timespec="seconds")
    print(f"{stamp} {message}", file=sys.stderr if error else sys.stdout, flush=True)


def monitor(args):
    previous = None
    probe_failed = False
    while True:
        try:
            status = read_status(args)
        except (OSError, subprocess.TimeoutExpired, RuntimeError, ValueError) as exc:
            if args.once or not probe_failed:
                report(f"读状态失败：{exc}", error=True)
            if args.once:
                return 1
            probe_failed = True
            time.sleep(args.interval)
            continue

        job = status["watch"]
        phase = job["phase"]
        details = job["details"]
        if phase == "error":
            report(f"封榜失败：{details['message']}", error=True)
            return 1
        if phase == "complete":
            sha = details.get("sha256", "")
            if (
                status["service"] != "Stopped"
                or details["epoch"] != status["snapshotEpoch"]
                or details["rankedMatches"] != status["snapshotMatches"]
                or details["rankedMatches"] != status["totalMatches"]
                or len(sha) != 64
                or any(char not in "0123456789abcdef" for char in sha.lower())
            ):
                report("封榜回执、榜单快照或服务状态不一致。", error=True)
                return 1
            report(
                f"已封榜并停判。Epoch {details['epoch']}，"
                f"{details['rankedMatches']} 局，末局 {details['lastMatch']}，SHA-256 {sha}。"
            )
            return 0
        if status["task"] != "Running":
            report(f"封榜任务未运行。状态 {status['task']}，阶段 {phase}。", error=True)
            return 1

        counts = {row["bot"]: row["matches"] for row in status["counts"]}
        current = (phase, status["totalMatches"], status["service"])
        if current != previous or probe_failed:
            focus = [f"{bot} {counts[bot]} 局" for bot in args.focus if bot in counts]
            fields = [
                phase,
                f"总计 {status['totalMatches']} 局",
                f"各席 {min(counts.values())}–{max(counts.values())} 局",
                *focus,
            ]
            if phase == "waiting":
                fields.append(f"距交手目标还差 {details['remainingPairGames']} 局")
            report("，".join(fields) + "。")
            previous = current
        if args.once:
            return 0
        probe_failed = False
        time.sleep(args.interval)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    connection = parser.add_mutually_exclusive_group(required=True)
    connection.add_argument("--host", help="SSH host or user@host")
    connection.add_argument("--local", action="store_true", help="Run on the Windows Elo server")
    parser.add_argument("--work-root", required=True, help="Absolute Windows Elo work path")
    parser.add_argument("--watch-dir", required=True, help="Freeze job directory under elo-data")
    parser.add_argument("--service", default="RAArenaElo", help="Windows Service name")
    parser.add_argument("--task", default="RAArenaS1FreezeOnce", help="Scheduled task name")
    parser.add_argument("--focus", action="append", default=[], help="Show a bot's match count")
    parser.add_argument("--interval", type=float, default=60, help="Seconds between polls")
    parser.add_argument("--once", action="store_true", help="Read status once and exit")
    parser.add_argument("--log", help="Append monitor messages to this UTF-8 file")
    args = parser.parse_args()
    if args.interval <= 0:
        parser.error("--interval must be positive")
    try:
        if args.log:
            with open(args.log, "a", encoding="utf-8", buffering=1) as log:
                with contextlib.redirect_stdout(log), contextlib.redirect_stderr(log):
                    return monitor(args)
        return monitor(args)
    except KeyboardInterrupt:
        return 130


if __name__ == "__main__":
    sys.exit(main())
