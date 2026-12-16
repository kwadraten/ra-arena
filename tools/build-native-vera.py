"""Install the optional native-vera practice host and desktop replay player."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "runtime/vera-adaptive"
SOURCE = CACHE / "source"
PACKAGE = ROOT / "engines/vera/adaptive"
REV = "5659482509ef8fa90fda3abf5377962c9463bd5c"
TREE = "99dfc46845225ed1470e57ffca7931eb0ea787679faac924ab4173e18e3d25c3"
SUFFIX = ".exe" if os.name == "nt" else ""


def verify(source):
    digest = hashlib.sha256()
    for path in sorted(source.rglob("*"), key=lambda p: p.relative_to(source).as_posix()):
        if path.is_symlink():
            raise SystemExit(f"Unexpected symlink {path}")
        if path.is_file():
            digest.update(path.relative_to(source).as_posix().encode() + b"\0")
            digest.update(hashlib.sha256(path.read_bytes()).digest())
    if digest.hexdigest() != TREE:
        raise SystemExit(f"Unexpected patched source tree at {source}. Check archive and patch.")


def prepare(archive):
    if SOURCE.exists() and not archive:
        verify(SOURCE)
        return
    CACHE.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=CACHE) as tmp:
        if not archive:
            archive = Path(tmp) / "vera.zip"
            urllib.request.urlretrieve(f"https://codeload.github.com/YuriPlanet/vera20k/zip/{REV}", archive)
        prefix = f"vera20k-{REV}/"
        with zipfile.ZipFile(archive) as z:
            for name in z.namelist():
                if not name.startswith(prefix) or ".." in name.split("/") or "\\" in name or ":" in name:
                    raise SystemExit(f"Unexpected archive entry {name}")
            z.extractall(tmp)
        source = Path(tmp) / prefix
        subprocess.run(["git", "-c", "core.autocrlf=false", "apply", "--unidiff-zero", "--whitespace=nowarn",
                        "--directory=" + source.relative_to(ROOT).as_posix(),
                        str(PACKAGE / "arena.patch")], cwd=ROOT, check=True)
        verify(source)
        if SOURCE.exists():
            verify(SOURCE)
        else:
            source.rename(SOURCE)


def build(manifest, profile, binary, installed):
    target = Path(os.environ.get("CARGO_TARGET_DIR", CACHE / "target")).resolve()
    dest = ROOT / "target" / profile / (installed + SUFFIX)
    env = os.environ.copy()
    if profile == "fast":
        env.setdefault("CARGO_PROFILE_FAST_OPT_LEVEL", "1")
        env.setdefault("CARGO_PROFILE_FAST_INCREMENTAL", "false")
        env.setdefault("CARGO_PROFILE_FAST_DEBUG", "0")
    subprocess.run(["cargo", "build", "--locked", "--manifest-path", str(manifest),
                    "--target-dir", str(target), "--profile", profile, "-p", binary, "--bin", binary],
                   cwd=ROOT, env=env, check=True)
    dest.parent.mkdir(parents=True, exist_ok=True)
    src = target / profile / (binary + SUFFIX)
    if src != dest:
        shutil.copy2(src, dest)
    print(dest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, help=f"local GitHub source zip for {REV}")
    parser.add_argument("--prepare-only", action="store_true", help="only prepare and verify sources")
    parser.add_argument("--host-only", action="store_true", help="skip building the desktop player")
    args = parser.parse_args()
    prepare(args.archive)
    if args.prepare_only:
        return
    build(PACKAGE / "Cargo.toml", "release", "ra-arena-vera-adaptive", "ra-arena-vera-adaptive")
    if not args.host_only:
        build(SOURCE / "Cargo.toml", "fast", "vera20k", "ra-arena-viewer-adaptive")


if __name__ == "__main__":
    main()
