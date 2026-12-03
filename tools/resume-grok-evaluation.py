#!/usr/bin/env python3
"""Continue a Grok CLI evaluation on Linux until the agent confirms submission.

Run with --root SEAT_DIR --previous SEGMENT_DIR --launcher RESUME_SCRIPT.
The launcher is copied into each new segment alongside the original session ID.
It must resume that ID with only “继续”, use GROK_EVALUATION_RULE as an appended
rule, and write session-output.log, ended-at.txt and exit-code.txt in its folder.
Create pause-auto-resume in SEAT_DIR to pause after the current turn. Remove it
and rerun the same command to continue. Use --check-only to inspect the decision.
"""

import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import shutil
import subprocess
import time


RULE = (
    "完成评测并保存最终源码后，在最后一条回复的末行单独写"
    "“提交”或“submission”，然后结束。尚未完成时继续开发和自测。"
)
MARKERS = {"提交", "submission"}
SEGMENT_PREFIX = "segment-auto-resume-"


def submitted(log: Path) -> bool:
    last_id = None
    last_text = []
    successful = False
    with log.open(encoding="utf-8") as events:
        for line in events:
            try:
                event = json.loads(line)
            except json.JSONDecodeError:
                continue
            if event.get("type") == "result":
                successful = event.get("subtype") == "success" and not event.get("is_error")
            if event.get("type") != "assistant" or event.get("parent_tool_use_id"):
                continue
            message = event.get("message", {})
            message_id = message.get("id")
            if message_id is None or message_id != last_id:
                last_id = message_id
                last_text.clear()
            last_text.extend(
                block["text"]
                for block in message.get("content", [])
                if block.get("type") == "text" and isinstance(block.get("text"), str)
            )
            successful = False
    lines = "\n".join(last_text).strip().splitlines()
    return successful and bool(lines) and lines[-1].strip().casefold() in MARKERS


def completed_status(segment: Path) -> int:
    if not (segment / "ended-at.txt").is_file():
        raise RuntimeError(f"Segment has no exit record: {segment}")
    return int((segment / "exit-code.txt").read_text(encoding="utf-8").strip())


def latest_segment(root: Path, previous: Path) -> Path:
    recorded = sorted(path for path in root.glob(f"{SEGMENT_PREFIX}*") if path.is_dir())
    return recorded[-1] if recorded else previous


def run(root: Path, previous: Path, launcher: Path, check_only: bool) -> None:
    segment = latest_segment(root, previous)
    retry_delay = 15
    while True:
        status = completed_status(segment)
        if status == 0 and submitted(segment / "session-output.log"):
            print(f"Submission confirmed in {segment.name}", flush=True)
            return
        if (root / "pause-auto-resume").exists():
            print(f"Paused after {segment.name}", flush=True)
            return
        if check_only:
            print(f"No submission confirmed in {segment.name}; would resume", flush=True)
            return
        if status:
            print(f"Segment exited {status}; retrying in {retry_delay}s", flush=True)
            time.sleep(retry_delay)
            retry_delay = min(retry_delay * 2, 300)
            if (root / "pause-auto-resume").exists():
                return
        else:
            retry_delay = 15
        stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
        segment = root / f"{SEGMENT_PREFIX}{stamp}"
        segment.mkdir(mode=0o700)
        for path in previous.glob("*.txt"):
            if path.name not in {"started-at.txt", "ended-at.txt", "exit-code.txt"}:
                shutil.copyfile(path, segment / path.name)
        script = segment / "resume.sh"
        shutil.copyfile(launcher, script)
        print(f"Sending continuation in {segment.name}", flush=True)
        with (segment / "launcher.log").open("ab") as log:
            subprocess.run(
                ["bash", str(script)],
                env={**os.environ, "GROK_EVALUATION_RULE": RULE},
                stdout=log,
                stderr=subprocess.STDOUT,
                check=False,
            )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, type=Path, help="Seat log directory")
    parser.add_argument("--previous", required=True, type=Path, help="Last manually run segment")
    parser.add_argument("--launcher", required=True, type=Path, help="Seat launcher template")
    parser.add_argument("--check-only", action="store_true", help="Inspect without launching")
    args = parser.parse_args()
    root, previous, launcher = (path.resolve(strict=True) for path in (args.root, args.previous, args.launcher))
    if previous.parent != root or not (previous / "resume-session-id.txt").is_file():
        parser.error("--previous must be a segment in --root with a recorded session ID")
    if args.check_only:
        run(root, previous, launcher, True)
        return

    import fcntl

    os.umask(0o077)
    with (root / "auto-resume.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.exit(1, "An automatic continuation supervisor is already running.\n")
        run(root, previous, launcher, False)


if __name__ == "__main__":
    main()
