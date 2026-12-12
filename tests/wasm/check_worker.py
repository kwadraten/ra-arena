"""Synthetic Wasm process checks. Run with a built ra-arena-wasm-worker executable."""
from pathlib import Path
import argparse
import json
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]


def module(body: bytes, *, pages=1, callback=b"on_frame"):
    """A no-import callback with one exported memory. All lengths fit one LEB byte."""
    def chunk(data):
        assert len(data) < 128
        return bytes([len(data)]) + data

    functions = [(callback, body)]
    if callback != b"on_frame":
        functions.append((b"on_frame", b""))
    count = len(functions)
    exports = bytes([count + 1]) + b"\x06memory\x02\0" + b"".join(
        chunk(name) + bytes([0, i]) for i, (name, _) in enumerate(functions))
    code = bytes([count]) + b"".join(chunk(b"\0" + instructions + b"\x0b") for _, instructions in functions)
    return (b"\0asm\x01\0\0\0"
            + b"\x01" + chunk(b"\x01\x60\0\0")
            + b"\x03" + chunk(bytes([count]) + bytes(count))
            + b"\x05" + chunk(bytes([1, 0, pages]))
            + b"\x07" + chunk(exports)
            + b"\x0a" + chunk(code))


def bad_property():
    # get(i64, i32, i32) -> i32. Unknown property IDs fail in the upstream
    # import layer, before the seat can answer Unsupported.
    def section(n, data):
        return bytes([n, len(data)]) + data
    return (b"\0asm\x01\0\0\0" +
            section(1, b"\x02\x60\x03\x7e\x7f\x7f\x01\x7f\x60\0\0") +
            section(2, b"\x01\x0cvera:sim@1.0\x03get\0\0") +
            section(3, b"\x01\x01") +
            section(5, b"\x01\0\x01") +
            section(7, b"\x02\x06memory\x02\0\x08on_frame\0\x01") +
            section(10, b"\x01\x0b\0\x42\0\x41\x7f\x41\0\x10\0\x1a\x0b"))


# Decrement memory[0] from 2**29 to zero at initialization. This finite job
# crosses the standalone operation cap. on_frame itself performs no work.
FINITE = module(b"\x41\0\x41\x80\x80\x80\x80\x02\x36\x02\0\x03\x40"
                b"\x41\0\x41\0\x28\x02\0\x41\x01\x6b\x36\x02\0\x41\0\x28\x02\0\x0d\0\x0b",
                callback=b"vera_init")


CASES = {
    "finite": (FINITE, "operation_limit"),
    "idle": (module(b""), None),
    "trap": (module(b"\0"), "trap"),
    # At one initial page a further 512 exceeds Limits::BOT. Trap if it succeeds.
    "memory": (module(b"\x41\x80\x04\x40\0\x41\x7f\x47\x04\x40\0\x0b"), None),
    # Grow to the exact 32 MiB boundary once. Store a byte in the last page.
    "grow": (module(b"\x3f\0\x41\x01\x46\x04\x40\x41\xff\x03\x40\0\x1a\x0b"
                    b"\x41\xff\xff\xff\x0f\x41\x01\x3a\0\0"), None),
    "property": (bad_property(), "invalid_import_call"),
    "busy": (module(b"\x03\x40\x0c\0\x0b"), "operation_limit"),
    "invalid": (b"\0asm\x01\0\0\0", "module_load"),
}


def check(worker):
    with tempfile.TemporaryDirectory() as tmp:
        bot = Path(tmp) / "bot.wasm"
        observation = (ROOT / "tests/protocol/moon-opening.json").read_bytes()
        for name, (data, reason) in CASES.items():
            bot.write_bytes(data)
            started = time.monotonic()
            run = subprocess.run([worker, bot], input=b"BOOT\n" + observation,
                                 capture_output=True, timeout=15)
            replies = list(map(json.loads, run.stdout.splitlines()))
            print(name, round(1000 * (time.monotonic() - started)), "ms", replies[-1:] or run.stderr[:150])
            assert run.returncode == 0 and replies
            if reason == "module_load":
                assert len(replies) == 1
            else:
                assert len(replies) == 2 and replies[0]["type"] == "ready"
            if reason:
                assert replies[-1]["type"] == "error" and replies[-1]["message"] == reason
            else:
                assert replies[-1] == dict(type="act", tick=0, actionIds=[])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("worker", type=Path)
    check(parser.parse_args().worker.resolve())
