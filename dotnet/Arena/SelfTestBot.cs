using System.Text.Json;

namespace RaArena;

// Synthetic trusted executable, only launched by the self-tests. Parse the wire
// independently of BotView so a renamed/missing member cannot round-trip silently.
internal static class SelfTestBot
{
    internal static BotSpec Spec(string scenario, params string[] values)
    {
        string exe = Environment.ProcessPath ?? throw new InvalidOperationException("Missing self-test process path");
        string[] args = ["--self-test-bot", scenario, .. values];
        if (Path.GetFileNameWithoutExtension(exe).Equals("dotnet", StringComparison.OrdinalIgnoreCase))
            args = [typeof(Program).Assembly.Location, .. args];
        return new("exe", exe, Args: args);
    }

    internal static int Run(string[] args)
    {
        if (args.Length == 0 || Console.ReadLine() != "BOOT") return 2;
        string scenario = args[0];
        Reply(new { type = "ready", protocolVersion = scenario == "old-version" ? 1 : 2, name = "fixture", version = "1.0" });
        if (scenario == "between")
        {
            // Start only once the parent has sampled the ready-time baseline.
            if (!SpinWait.SpinUntil(() => File.Exists(args[1]), 15000)) return 2;
            using var me = System.Diagnostics.Process.GetCurrentProcess();
            var end = me.TotalProcessorTime + TimeSpan.FromMilliseconds(200);
            do { Thread.SpinWait(4096); me.Refresh(); } while (me.TotalProcessorTime < end);
            File.WriteAllText(args[1] + ".done", "");
        }
        int decisions = 0;
        while (Console.ReadLine() is { } line)
        {
            using var document = JsonDocument.Parse(line);
            var view = document.RootElement;
            int tick = view.GetProperty("tick").GetInt32();
            var actions = view.GetProperty("actions");
            JsonElement Action(string kind) => actions.EnumerateArray().First(a => Text(a, "kind") == kind);
            string Id(JsonElement a) => Text(a, "id");
            void Act(params string[] ids) => Reply(new { type = "act", tick, actionIds = ids });

            switch (scenario)
            {
                case "projected-yr":
                    var unit = view.GetProperty("units")[0];
                    Require(tick == 8 && Int(view, "frame") == 45 && Int(view, "maxOrdersPerStep") == 1 &&
                        Int(view.GetProperty("economy"), "credits") == 9800 && Text(view.GetProperty("buildings")[0], "type") == "GAPOWR" &&
                        view.GetProperty("enemies").GetArrayLength() == 0 && Text(unit, "id") == "u1" &&
                        Text(unit, "category") == "vehicle" && Int(unit, "health") == 95 && !unit.TryGetProperty("hp", out _) &&
                        Int(view.GetProperty("terrain")[0], "kind") == 0 && !line.Contains("1054293", StringComparison.Ordinal),
                        "YR observation fields and raw ID redaction");
                    Act(Id(Action("attack_move")));
                    break;
                case "economy":
                    var q = view.GetProperty("production");
                    var e = view.GetProperty("enemies");
                    var place = actions.EnumerateArray().Where(a => Text(a, "kind") == "place").ToArray();
                    Require(Text(q[0], "type") == "GAPOWR" && Text(q[0], "state") == "ready" && Int(q[0], "progress") == 100 &&
                        Text(q[2], "state") == "paused" && Int(q[2], "queued") == 2 &&
                        Text(q[3], "category") == "naval" && Text(q[3], "state") == "queued" && e.GetArrayLength() == 1 &&
                        Text(e[0], "id") == "e1" && Text(e[0], "type") == "MTNK" && Int(e[0], "health") == 80 &&
                        place.Length == 2 && Int(place[0], "x") == 9 && Text(place[0], "type") == "GAPOWR" && Text(place[1], "category") == "defense" &&
                        Text(Action("attack"), "target") == "e1" && Text(Action("resume"), "type") == "MTNK" &&
                        Text(Action("cancel"), "type") == "DLPH", "economy, production offers and visible target fields");
                    Act(Id(place[0]));
                    break;
                case "neutral-capture":
                    var n = view.GetProperty("neutralBuildings")[0];
                    Require(Text(n, "type") == "CAOILD" && !view.GetProperty("enemies").EnumerateArray().Any(enemy => Id(enemy) == Id(n)),
                        "neutral contact distinct from enemies");
                    Act(Id(actions.EnumerateArray().Single(a => Text(a, "kind") == "capture" && Text(a, "target") == Id(n))));
                    break;
                case "batch":
                    Require(Int(view, "maxOrdersPerStep") == 3 &&
                        view.GetProperty("units")[0].GetProperty("capabilities")[0].GetString() == "move" &&
                        Text(view.GetProperty("superweapons")[1], "type") == "NoTarget" &&
                        view.GetProperty("superweaponTimers")[0].GetProperty("framesRemaining").GetInt32() == 2384,
                        "VR1 actor and superweapon capabilities and countdown");
                    Act($"r:{tick}:move:u1:25:25", $"r:{tick}:scatter:u2", $"r:{tick}:superweapon:NoTarget");
                    break;
                case "move":
                case "slow-move":
                    if (scenario == "slow-move") Thread.Sleep(150);
                    Require(Text(view.GetProperty("units")[0], "id") == "u1", "owned actor alias");
                    Act(Id(Action("move")));
                    break;
                case "trace":
                    Reply(new { type = "act", tick, actionIds = new[] { Id(Action("produce")) }, log = new[] { "ERROR example", "visible" } });
                    break;
                case "surrender":
                    if (decisions == 0) Act(Id(Action("surrender")));
                    else Act();
                    break;
                case "between":
                case "wait":
                    Act();
                    break;
                case "single-wait":
                    Reply(new { type = "act", tick, actionId = "wait" });
                    break;
                case "wait-log":
                    Reply(new { type = "act", tick, actionIds = Array.Empty<string>(), log = new[] { "SYNTHETIC_PRIVATE_LOG" } });
                    break;
                case "bad-log":
                    Reply(new { type = "act", tick, actionIds = Array.Empty<string>(), log = new[] { 123 } });
                    break;
                case "stall":
                    Thread.Sleep(800);
                    // Assert we actually kept the same child after the first stall.
                    Require(Int(view, "frame") == int.Parse(args[decisions + 1], System.Globalization.CultureInfo.InvariantCulture),
                        "worker remains responsive across successive decisions");
                    Act();
                    break;
                case "raw": Console.WriteLine(args[1]); break;
                case "ids": Act(args[1..]); break;
                case "too-many": Act(Id(actions[1]), Id(actions[1])); break;
                case "stale": Reply(new { type = "act", tick = tick - 1, actionIds = Array.Empty<string>() }); break;
                case "both": Reply(new { type = "act", tick, actionIds = Array.Empty<string>(), actionId = (string?)null }); break;
                case "non-array": Reply(new { type = "act", tick, actionIds = "wait" }); break;
                case "sparse": Reply(new { type = "act", tick, actionIds = new[] { "r:2:stop:u1", null, "r:2:scatter:u2" } }); break;
                case "exit": return 11;
                case "error":
                    Console.Error.WriteLine("CLASSIFIED_STDERR: private.cpp:17");
                    Console.WriteLine("""{"type":"error","message":"CLASSIFIED_RUNTIME: private.cpp:17"}""");
                    return 2;
                case "size":
                    Console.Write(new string('x', 20 * 1024));
                    Console.Out.Flush();
                    Thread.Sleep(Timeout.Infinite);
                    break;
                case "timeout": Thread.Sleep(Timeout.Infinite); break;
                case "cpu-spin":
                    while (true) Thread.SpinWait(4096);
                default: return 2;
            }
            decisions++;
        }
        return 0;
    }

    private static string Text(JsonElement element, string name) => element.GetProperty(name).GetString()!;
    private static int Int(JsonElement element, string name) => element.GetProperty(name).GetInt32();
    private static void Reply<T>(T reply) => Console.WriteLine(JsonSerializer.Serialize(reply));
    private static void Require(bool condition, string message)
    {
        if (!condition) throw new InvalidDataException($"Self-test fixture: {message}");
    }
}
