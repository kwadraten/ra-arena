#!/usr/bin/env bash
# Bootstrap & environment verification script for 64-core Linux (SA3) CVM nodes.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEFAULT_REPO_ROOT="$(cd "${SCRIPT_DIR}/../../../../.." && pwd)"

REPO_ROOT="${ARES_REPO_ROOT:-${DEFAULT_REPO_ROOT}}"
YR_DIR="${YR_DIR:-}"
DO_CHECK=0
DO_BUILD=0

REQUIRED_YR_FILES=(
  "gamemd.exe"
  "ra2.mix"
  "ra2md.mix"
  "multimd.mix"
  "expandmd01.mix"
  "langmd.mix"
  "language.mix"
)

usage() {
  cat <<'EOF'
Usage: cloud_bootstrap.sh [--check] [--build] [--yr-dir DIR] [--repo-root DIR]

Options:
  --check           Verify CPU, RAM, disk, Rust 1.98+, .NET 8, Python 3.11+, and 7 YR files
  --build           Build Linux ra-arena-vera, RaArena, and ares-bot from mounted repo
  --yr-dir DIR      Directory containing the 7 lowercase retail YR files (default: <repo>/runtime/yr)
  --repo-root DIR   Path to RA Arena repository root
  -h, --help        Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --check)
      DO_CHECK=1
      shift
      ;;
    --build)
      DO_BUILD=1
      shift
      ;;
    --yr-dir)
      YR_DIR="$2"
      shift 2
      ;;
    --repo-root)
      REPO_ROOT="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ -z "${YR_DIR}" ]]; then
  YR_DIR="${REPO_ROOT}/runtime/yr"
fi

if [[ "${DO_CHECK}" -eq 0 && "${DO_BUILD}" -eq 0 ]]; then
  DO_CHECK=1
fi

ver_ge() {
  local actual="$1"
  local minimum="$2"
  local a1 a2 b1 b2
  a1="${actual%%.*}"
  a2="${actual#*.}"
  a2="${a2%%.*}"
  b1="${minimum%%.*}"
  b2="${minimum#*.}"
  b2="${b2%%.*}"
  if (( a1 > b1 )); then
    return 0
  elif (( a1 == b1 && a2 >= b2 )); then
    return 0
  fi
  return 1
}

check_env() {
  local failures=0

  echo "=== Host Resources ==="
  echo "OS: $(uname -srm)"
  if command -v nproc >/dev/null 2>&1; then
    echo "CPU cores: $(nproc)"
  fi
  if command -v free >/dev/null 2>&1; then
    free -h | awk 'NR<=2{print}'
  fi
  df -h "${REPO_ROOT}" | awk 'NR<=2{print}'

  echo ""
  echo "=== Toolchain Checks ==="
  if command -v rustc >/dev/null 2>&1; then
    local rust_ver
    rust_ver="$(rustc --version | awk '{print $2}')"
    if ver_ge "${rust_ver}" "1.98"; then
      echo "OK rustc: ${rust_ver}"
    else
      echo "FAIL rustc ${rust_ver} < 1.98" >&2
      failures=$((failures + 1))
    fi
  else
    echo "FAIL rustc not found (need 1.98+)" >&2
    failures=$((failures + 1))
  fi

  if command -v dotnet >/dev/null 2>&1; then
    local dotnet_ver dotnet_major
    dotnet_ver="$(dotnet --version)"
    dotnet_major="${dotnet_ver%%.*}"
    if [[ "${dotnet_major}" -eq 8 ]]; then
      echo "OK dotnet: ${dotnet_ver}"
    else
      echo "FAIL dotnet ${dotnet_ver} (need .NET 8.x)" >&2
      failures=$((failures + 1))
    fi
  else
    echo "FAIL dotnet not found (need .NET 8)" >&2
    failures=$((failures + 1))
  fi

  if command -v python3 >/dev/null 2>&1; then
    local py_ver
    py_ver="$(python3 --version | awk '{print $2}')"
    if ver_ge "${py_ver}" "3.11"; then
      echo "OK python3: ${py_ver}"
    else
      echo "FAIL python3 ${py_ver} < 3.11" >&2
      failures=$((failures + 1))
    fi
  else
    echo "FAIL python3 not found (need 3.11+)" >&2
    failures=$((failures + 1))
  fi

  echo ""
  echo "=== Retail YR Files (${YR_DIR}) ==="
  if [[ ! -d "${YR_DIR}" ]]; then
    echo "FAIL YR_DIR missing: ${YR_DIR}" >&2
    failures=$((failures + 1))
  else
    local f
    for f in "${REQUIRED_YR_FILES[@]}"; do
      if [[ -f "${YR_DIR}/${f}" ]]; then
        echo "OK ${f}"
      else
        echo "FAIL missing lowercase file: ${YR_DIR}/${f}" >&2
        failures=$((failures + 1))
      fi
    done
  fi

  if [[ "${failures}" -gt 0 ]]; then
    echo "Environment check failed (${failures} error(s))." >&2
    return 1
  fi
  echo "Environment check OK."
}

build_binaries() {
  echo "=== Building Linux Binaries ==="
  echo "[1/3] Building ra-arena-vera..."
  (cd "${REPO_ROOT}" && cargo build --release --locked -p ra-arena-vera)

  echo "[2/3] Building RaArena..."
  dotnet build "${REPO_ROOT}/dotnet/Arena/Arena.csproj" -c Release

  echo "[3/3] Building ares-bot..."
  (cd "${REPO_ROOT}/sparring/rust/ares" && cargo build --profile fast --locked -p ares-bot)

  echo "Built binaries:"
  echo "  host:  ${REPO_ROOT}/target/release/ra-arena-vera"
  echo "  judge: ${REPO_ROOT}/dotnet/Arena/bin/Release/net8.0/RaArena"
  echo "  bot:   ${REPO_ROOT}/sparring/rust/ares/target/fast/ares-bot"
}

if [[ "${DO_CHECK}" -eq 1 ]]; then
  check_env
fi

if [[ "${DO_BUILD}" -eq 1 ]]; then
  build_binaries
fi
