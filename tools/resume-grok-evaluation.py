#!/usr/bin/env python3
"""Continue a Grok evaluation until explicit submission or the wake-up limit.

Run with --root SEAT_DIR --previous SEGMENT_DIR --launcher RESUME_SCRIPT
and --bot-dir BOT_DIR. Use --prior-wakes for counted wake-ups before SEGMENT_DIR.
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
import tempfile
import time


RULE = (
    "完成评测并保存最终源码后，在最后一条回复的末行单独写"
    "“提交”或“submission”，然后结束。尚未完成时继续开发和自测。"
)
MARKERS = {"提交", "submission"}
SEGMENT_PREFIX = "segment-auto-resume-"
MAX_WAKES = 10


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


def save_at_limit(root: Path, segment: Path, bot_dir: Path) -> None:
    target = root / "submission-wake-limit"
    if not target.exists():
        if not (bot_dir / "bot.json").is_file():
            raise RuntimeError(f"No bot manifest to submit: {bot_dir}")
        with tempfile.TemporaryDirectory(prefix=".submission-", dir=root) as temporary:
            snapshot = Path(temporary) / "submission"
            snapshot.mkdir()
            shutil.copytree(bot_dir, snapshot / "bot", symlinks=True)
            manifest = {"reason": "wake_limit", "wakes": MAX_WAKES, "segment": segment.name}
            (snapshot / "submission.json").write_text(json.dumps(manifest) + "\n", encoding="utf-8")
            snapshot.rename(target)
    print(f"Wake-up limit reached after {segment.name}; organizer submission saved to {target}", flush=True)


def run(root: Path, previous: Path, launcher: Path, bot_dir: Path, prior_wakes: int, check_only: bool) -> None:
    recorded = sorted(path for path in root.glob(f"{SEGMENT_PREFIX}*") if path.is_dir())
    history = [previous, *recorded]
    segment = history[-1]
    wakes = prior_wakes + sum(completed_status(path) == 0 for path in history[:-1])
    retry_delay = 15
    while True:
        status = completed_status(segment)
        if status == 0 and submitted(segment / "session-output.log"):
            print(f"Submission confirmed in {segment.name}", flush=True)
            return
        if (root / "pause-auto-resume").exists():
            print(f"Paused after {segment.name}", flush=True)
            return
        if status == 0 and wakes >= MAX_WAKES:
            if check_only:
                print(f"Wake-up limit reached after {segment.name}; would save organizer submission", flush=True)
            else:
                save_at_limit(root, segment, bot_dir)
            return
        if check_only:
            print(f"No submission confirmed in {segment.name}; {wakes}/{MAX_WAKES} wake-ups used", flush=True)
            return
        if status:
            stderr = segment / "session-stderr.log"
            detail = stderr.read_text(encoding="utf-8", errors="replace").casefold() if stderr.is_file() else ""
            if not any(marker in detail for marker in (
                "connection reset", "connection refused", "econnreset", "network error",
                "stream error", "stream interrupted", "stream ended prematurely", "fetch failed",
            )):
                print(f"Segment exited {status} in {segment.name}; paused for operator review", flush=True)
                return
            print(f"Segment exited {status}; retrying in {retry_delay}s", flush=True)
            time.sleep(retry_delay)
            retry_delay = min(retry_delay * 2, 300)
            if (root / "pause-auto-resume").exists():
                return
        else:
            retry_delay = 15
            wakes += 1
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
    parser.add_argument("--bot-dir", required=True, type=Path, help="Bot source directory to snapshot at the limit")
    parser.add_argument("--prior-wakes", type=int, default=0, help="Counted wake-ups before --previous")
    parser.add_argument("--check-only", action="store_true", help="Inspect without launching")
    args = parser.parse_args()
    root, previous, launcher = (path.resolve(strict=True) for path in (args.root, args.previous, args.launcher))
    bot_dir = args.bot_dir.resolve(strict=True)
    if not 0 <= args.prior_wakes <= MAX_WAKES:
        parser.error(f"--prior-wakes must be between 0 and {MAX_WAKES}")
    if not bot_dir.is_dir() or root.is_relative_to(bot_dir) or bot_dir.is_relative_to(root):
        parser.error("--bot-dir must be a source directory separate from --root")
    if previous.parent != root or not (previous / "resume-session-id.txt").is_file():
        parser.error("--previous must be a segment in --root with a recorded session ID")
    if args.check_only:
        run(root, previous, launcher, bot_dir, args.prior_wakes, True)
        return

    import fcntl

    os.umask(0o077)
    with (root / "auto-resume.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.exit(1, "An automatic continuation supervisor is already running.\n")
        run(root, previous, launcher, bot_dir, args.prior_wakes, False)


if __name__ == "__main__":
    main()
