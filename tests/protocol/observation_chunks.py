"""Independent public decision framing vectors for both SDK consumers."""
import hashlib
import json
from pathlib import Path
import subprocess


def packet(body):
    parts = [body[i:i+2048] for i in range(0, len(body), 2048)]
    header = f"OBS1 {len(body)} {len(parts)} {hashlib.sha256(body).hexdigest()}\n".encode()
    return [header, *(f"PART1 {i} ".encode()+p+b"\n" for i, p in enumerate(parts))]


def check_parts(command, cwd):
    sample = json.loads(Path(__file__).with_name("modes.json").read_bytes())[0]
    suffix = json.dumps(sample, separators=(",", ":")).encode()[1:]
    prefix = b'{"future":"'
    # The first byte of a three-byte code point ends the first part.
    start = prefix + b'x'*(2047-len(prefix)) + b'\xe5\x9c\xb0",'
    def body(size):
        return start + b" " * (size-len(start)-len(suffix)) + suffix

    def run(payload):
        proc = subprocess.run(command, input=b"BOOT\n"+payload, cwd=cwd, capture_output=True, timeout=15)
        ready, response = map(json.loads, proc.stdout.splitlines())
        assert ready["capability"] == "match-info-chunks-v1"
        return response

    expected = run(json.dumps(sample).encode()+b"\n")
    assert expected["type"] == "act"
    for size in (4096, 4097, 4151, 4152, 8191, 1048576):
        assert run(b"".join(packet(body(size)))) == expected
    header, a, b, c = packet(body(4200))
    for payload in [
        header, header+a+b, header+a+c, header+b+a+c, header+a+a+c,
        header+a+b+c[:-1], header+a+b+c[:-2]+b"\n", header+a+b+c[:-1]+b"x\n",
        header+a.replace(b"x", b"y", 1)+b+c, header.replace(b"4200", b"04200")+a+b+c,
        header.replace(b" 3 ", b" 4 ")+a+b+c, header.replace(b"4200", b"1048577"),
        header[:-2]+b"Z\n"+a+b+c, header+a+b.replace(b"PART1 1 ",b"PART1 01 ")+c,
    ]:
        error = run(payload)
        assert error["type"] == "error" and error["category"] == "protocol_error", error
    print("Chunk framing, split UTF-8, SHA-256, size and sequence checks passed")
