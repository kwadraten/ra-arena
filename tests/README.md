# RA Arena C++ regression fixtures

## CnCNet live batch smoke (Windows x64)

Prerequisites: staged YR runtime, current `ArenaBridge.dll`, the VERA host for the retail `b2` map, and a trusted MSVC build environment. From the repository root:

```powershell
python tools/build-cpp-bot.py --bot tests/bots/cpp-live-batch --out runtime/cpp-live-batch
dotnet run --project dotnet/Arena -c Release -- run --engine cncnet --mode headless --config tests/cpp-live-batch.json --allow-exe-bots --round 1 --out runs/cpp-live-batch
```

Both seats use the organizer's freshly built fixture as `kind: exe`: the CnCNet compatibility backend does not support staged `cpp` seats. This is a local test, not a sandbox or a ranked configuration. In `results.jsonl`, expect both `botWorkers` to be `external`, no bot faults, and at least one `ordersPerStep` bucket above 1. Neither bot intentionally attacks, so a frame-limit `timeout` (runner exit 2 when every result is a timeout) is expected. With separately staged runtime/bridge files, use `--runtime` and `--bridge` to point the judge at them.

## Coverage of retired fixtures

The above fixture replaces the basic batch smoke formerly driven by `live-multi` and `live-yr-batch`; it does not reproduce the old near-frame-limit or scenario-specific assertions. The old Lua live configurations were `live-{contact,multi,slow,special,tech,transport,transport-modes,yr-batch,yr-missions,yr-orders,yr-p5c,yr-service,yr-super}.json`. Their Lua bots, bespoke SDK map generators, and Lua Iron factory-speed/mixed-tech integration fixtures were removed. The multi-file Lua packaging fixture and Lua-specific Iron/mock checks were also removed.

`dotnet run --project dotnet/Arena -c Release -- self-test` covers synthetic YR1 observation projection and visibility, current action aliases and caps, mailbox batch encoding and ACK rules, native trace receipts, and map/spawn setup. Synthetic external-process and fake-VERA tests cover CPU budgets, realtime deadlines, and platform stalls. None of those synthetic checks establishes live retail behavior for production/tech, transports, special actions, missions, service, or superweapons; the retired scenario-specific live assertions are not claimed as preserved coverage.
