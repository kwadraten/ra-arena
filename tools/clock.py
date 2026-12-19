#!/usr/bin/env python3
"""Stage countdown clock for RA Arena timed evaluation stages.

Usage:
  Initialize at the start of a stage (organizer):
    python clock.py init --stage prep --minutes 60
    python clock.py init --stage half1 --minutes 120 --file /path/to/.clock.json

  Check remaining time (contestant / agent):
    python clock.py
    python clock.py --json
    python clock.py --file /path/to/.clock.json
"""

from __future__ import annotations

import argparse
from datetime import datetime, timedelta, timezone
import json
from pathlib import Path
import sys


DEFAULT_CLOCK_FILES = (".clock.json", "clock.json")


def parse_iso(ts: str) -> datetime:
    dt = datetime.fromisoformat(ts.replace("Z", "+00:00"))
    if dt.tzinfo is None:
        dt = dt.astimezone()
    return dt


def format_duration(seconds: int) -> str:
    if seconds <= 0:
        return "0s"
    hours, rem = divmod(seconds, 3600)
    minutes, secs = divmod(rem, 60)
    parts: list[str] = []
    if hours:
        parts.append(f"{hours}h")
    if minutes or hours:
        parts.append(f"{minutes}m")
    parts.append(f"{secs}s")
    return "".join(parts)


def find_clock_file(explicit: str | None) -> Path:
    if explicit:
        return Path(explicit)
    for base in (Path.cwd(), Path(__file__).resolve().parent):
        for name in DEFAULT_CLOCK_FILES:
            candidate = base / name
            if candidate.exists():
                return candidate
    return Path.cwd() / DEFAULT_CLOCK_FILES[0]


def cmd_init(args: argparse.Namespace) -> int:
    now = datetime.now().astimezone()
    deadline = now + timedelta(minutes=args.minutes)
    out = Path(args.file) if args.file else Path.cwd() / DEFAULT_CLOCK_FILES[0]
    payload = {
        "stage": args.stage,
        "startedAt": now.isoformat(timespec="seconds"),
        "durationMinutes": args.minutes,
        "deadlineAt": deadline.isoformat(timespec="seconds"),
    }
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"initialized {out}: stage={args.stage} duration={args.minutes}m deadline={payload['deadlineAt']}")
    return 0


def cmd_status(args: argparse.Namespace) -> int:
    now = datetime.now().astimezone()
    stage = "stage"
    if args.deadline:
        deadline = parse_iso(args.deadline)
    else:
        clock_path = find_clock_file(args.file)
        if not clock_path.exists():
            print(f"clock file not found: {clock_path}", file=sys.stderr)
            return 1
        data = json.loads(clock_path.read_text(encoding="utf-8"))
        stage = str(data.get("stage") or "stage")
        deadline = parse_iso(str(data["deadlineAt"]))

    remaining_sec = max(0, int((deadline - now).total_seconds()))
    expired = now >= deadline
    if args.json:
        print(
            json.dumps(
                {
                    "stage": stage,
                    "now": now.isoformat(timespec="seconds"),
                    "deadlineAt": deadline.isoformat(timespec="seconds"),
                    "remainingSeconds": remaining_sec,
                    "remaining": format_duration(remaining_sec),
                    "expired": expired,
                },
                ensure_ascii=False,
            )
        )
    else:
        status = "EXPIRED" if expired else format_duration(remaining_sec)
        print(
            f"stage={stage} remaining={status} ({remaining_sec}s) "
            f"deadline={deadline.isoformat(timespec='seconds')}"
        )
    return 2 if (args.strict and expired) else 0


def main() -> int:
    parser = argparse.ArgumentParser(description="RA Arena stage countdown clock")
    sub = parser.add_subparsers(dest="command")

    p_init = sub.add_parser("init", help="Write stage clock state file")
    p_init.add_argument("--stage", default="stage", help="Stage name (e.g. prep, half1, half2)")
    p_init.add_argument("--minutes", type=float, required=True, help="Stage duration in minutes")
    p_init.add_argument("--file", help="Clock state file path (default: ./.clock.json)")

    parser.add_argument("--file", help="Clock state file path (default: ./.clock.json)")
    parser.add_argument("--deadline", help="Override deadline ISO-8601 timestamp")
    parser.add_argument("--json", action="store_true", help="Print JSON output")
    parser.add_argument("--strict", action="store_true", help="Exit with code 2 if expired")

    args = parser.parse_args()
    if args.command == "init":
        return cmd_init(args)
    return cmd_status(args)


if __name__ == "__main__":
    raise SystemExit(main())
