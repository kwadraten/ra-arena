using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace RaArena;

internal static partial class TraceCommand
{
    // Read the seat stream in order: even a skipped bot dispatch can update the
    // terrain mirror and aliases. Never expose a synthesized view on mismatch.
    private static IEnumerable<JsonElement> Observations(string path, bool rebuild)
    {
        var head = Header(path);
        if (!rebuild || Int(head, "traceVersion") == 1) return Steps(path);
        if (Int(head, "projectionVersion") != 1) throw new InvalidDataException("Unsupported projection version");
        return Rebuild(path, head);
    }

    private static IEnumerable<JsonElement> Rebuild(string path, JsonElement head)
    {
        int seat = (VideoDirector.SeatOf(Text(head, "seat")) ?? throw new InvalidDataException("Invalid seat")) - 1;
        string dir = Path.GetFullPath(Path.Combine(Path.GetDirectoryName(path)!, "..", ".."));
        string name = $"round-{Int(head, "round")}.json";
        string replay = Path.Combine(dir, "replays", name);
        string config = Path.Combine(dir, "engine", name);
        JsonElement result = default;
        int sent = 0, previous = -1;
        foreach (var record in Read(path).Skip(1))
        {
            if (result.ValueKind != JsonValueKind.Undefined)
                throw new InvalidDataException("Unexpected data after compact trace footer");
            if (Text(record, "type") == "result") result = record.Clone();
            else
            {
                if (Text(record, "type") != "step" || Int(record, "step") <= previous)
                    throw new InvalidDataException("Invalid compact trace step sequence");
                previous = Int(record, "step");
                sent++;
            }
        }
        if (result.ValueKind != JsonValueKind.Object ||
            Optional(result, "sentSteps") is {} count && count.GetInt32() != sent ||
            !File.Exists(replay) || !File.Exists(config) ||
            Text(result, "replaySha256") != BotTrace.Digest(replay) || Text(result, "roomSha256") != BotTrace.Digest(config))
            throw new InvalidDataException("Compact trace requires its original sealed replay and engine config");
        using var room = JsonDocument.Parse(File.ReadAllBytes(config));
        bool Flag(string key) => Optional(room.RootElement, key)?.GetBoolean() == true;
        var mirror = Flag("terrainDelta") ? new TerrainMirror() : null;
        var own = new Dictionary<int,string>();
        var contacts = new EnemyAliases();
        var identity = Optional(room.RootElement, "identitySeats") is { } ids && ids.EnumerateArray().Any(s => s.GetInt32() == seat)
            ? new IdentityHistory() : null;
        int[] rally = head.GetProperty("rally").Deserialize<int[]>()!;
        int cap = 4096, interval = Int(head, "intervalFrames");
        if (interval <= 0) throw new InvalidDataException("Invalid interval");
        var info = ProjectionHost.Start(replay, config);
        info.ArgumentList.Add("--trace-views");
        info.ArgumentList.Add(seat.ToString());
        using var proc = Process.Start(info) ?? throw new InvalidDataException("Verifier did not start");
        using var records = Steps(path).GetEnumerator();
        bool more = records.MoveNext();
        try
        {
            while (proc.StandardOutput.ReadLine() is { } line)
            {
                if (!line.StartsWith("VR ",StringComparison.Ordinal)) continue;
                string[] parts = line.Split(' ');
                int frame = Number(parts[1],"frame"), length = Number(parts[2],"length");
                if (length > NativeView.FileCap) throw new InvalidDataException("Invalid view size");
                var data = new char[length];
                if (proc.StandardOutput.ReadBlock(data) != length) throw new InvalidDataException("Truncated projection");
                var view = NativeView.ParseVera(data, Flag("terrainGems"), mirror, Flag("mapObjects"), Flag("transportCargo"), Flag("unitState"), Flag("observations"),
                    Optional(room.RootElement, "placeableSeats") is { } seats && seats.EnumerateArray().Any(s => s.GetInt32() == seat), Flag("terrainIntel"), identity is not null);
                var bot = view.Filter(frame / interval, rally, own, contacts, Int(head, "maxOrdersPerStep"), identity);
                if (!more || frame < Int(records.Current, "frame")) continue;
                var row = records.Current;
                if (Optional(row, "orderResults") is {} results)
                    bot = bot with { OrderResults = results.Deserialize<OrderResult[]>(Program.Json) };
                if (Optional(row, "jobOrigins") is { } origins && bot.ProductionJobs is { } jobs)
                    for (int i = 0; i < jobs.Length; i++)
                        if (origins.TryGetProperty(jobs[i].JobId, out var pair))
                            jobs[i] = jobs[i] with { Tick = pair[0].GetInt32(), Index = pair[1].GetInt32() };
                if (Optional(row, "matchInfo") is {} update)
                    bot = bot with { MatchInfo = update.Deserialize<MatchInfo>(Program.Json) };
                var bytes = BotSession.EncodeObservation(bot, Text(row, "format"), ref cap);
                if (view.Frame != frame || frame != Int(row, "frame") || bot.Tick != Int(row,"step") ||
                    bytes.Length != Int(row, "observationBytes") ||
                    Convert.ToHexString(SHA256.HashData(bytes.Span)) != Text(row,"sha256"))
                    throw new InvalidDataException($"Trace reconstruction mismatch at frame {frame} (check engine and protocol version)");
                var obj = JsonNode.Parse(row.GetRawText())!.AsObject();
                obj["observation"] = bytes.Span[0] == (byte)'{' ? JsonNode.Parse(bytes.Span) :
                    JsonSerializer.SerializeToNode(bot, BotTrace.Json);
                yield return JsonSerializer.SerializeToElement(obj);
                more = records.MoveNext();
            }
            proc.WaitForExit();
            if (proc.ExitCode != 0 || more) throw new InvalidDataException("Incomplete trace projection or replay verification failed");
        }
        finally
        {
            if (!proc.HasExited) { proc.Kill(entireProcessTree: true); proc.WaitForExit(); }
        }
    }
}

internal static class ProjectionHost
{
    internal static ProcessStartInfo Start(string replay, string config)
    {
        var root = RunOptions.ProjectRoot();
        var host = Environment.GetEnvironmentVariable("RA_ARENA_VERA_HOST")
            ?? Path.Combine(root, "target", "release", OperatingSystem.IsWindows() ? "ra-arena-vera.exe" : "ra-arena-vera");
        return new ProcessStartInfo(host)
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true,
            ArgumentList = { "verify", "--replay", replay, "--config", config, "--ra2-dir", GameDir.Resolve(null, root, ra2: null) }
        };
    }
}
