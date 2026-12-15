using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace RaArena;

// Only the review/ subtree is needed by an offline consumer. It contains no replay
// inputs, bot logs, stable object handles or private observations.
internal static class ReviewCommand
{
    private sealed record Index(int Version, int Round, string StateHash, string ReplaySha256,
        string SnapshotsSha256, string OrdersSha256, int Frames, int Hz, string Status, string[] Winners,
        Dictionary<string, string> Coverage, string? EventsSha256 = null, string? RoomSha256 = null);

    private static string Digest(Stream input) => Convert.ToHexString(SHA256.HashData(input));
    private static string Digest(string path)
    {
        using var file = File.OpenRead(path);
        return Digest(file);
    }

    private static JsonObject Parse(string text) =>
        JsonNode.Parse(text)?.AsObject() ?? throw new InvalidDataException("Missing review data");

    internal static void Publish(string output, int round, RoundObservation result, string replay,
        string snapshots, string orders)
    {
        string dir = Directory.CreateDirectory(Path.Combine(output, "review", $"round-{round}")).FullName;
        var opening = Parse(File.ReadLines(snapshots).First());
        int hz = opening["hz"]!.GetValue<int>();
        var coverage = opening["players"]!.AsObject().ToDictionary(p => p.Key,
            p => p.Value!["orderCoverage"]!.GetValue<string>());
        if (hz <= 0 || opening["frame"]!.GetValue<int>() != 0 ||
            Parse(File.ReadLines(snapshots).Last())["frame"]!.GetValue<int>() != result.GameTimeFrames)
            throw new InvalidDataException("Incomplete review snapshots");
        var events = Path.ChangeExtension(snapshots, "events.jsonl");
        bool visuals = opening["projectiles"] is JsonArray;
        var index = new Index(visuals ? 2 : 1, round, result.StateHash!, Digest(replay), Digest(snapshots), Digest(orders),
            result.GameTimeFrames, hz, result.Result.Status, result.Result.WinningSeats, coverage,
            visuals ? Digest(events) : null,
            visuals ? Digest(Path.Combine(output, "engine", $"round-{round}.json")) : null);
        if (visuals) File.Move(events, Path.Combine(dir, "events.jsonl"));
        File.Move(snapshots, Path.Combine(dir, "snapshots.jsonl"));
        File.Move(orders, Path.Combine(dir, "orders.jsonl"));
        // Publish the completion marker last.
        string temp = Path.Combine(dir, "index.tmp");
        Assets.WriteJson(temp, index);
        File.Move(temp, Path.Combine(dir, "index.json"));
    }

    private static IEnumerable<JsonObject> Rows(string dir, string name, string expected)
    {
        using var file = File.OpenRead(Path.Combine(dir, name + ".jsonl"));
        if (Digest(file) != expected) throw new InvalidDataException("Review file differs from the verified round");
        file.Position = 0;
        using var lines = new StreamReader(file);
        while (lines.ReadLine() is { } line) yield return Parse(line);
    }

    private static int Number(string text, int max = int.MaxValue) =>
        int.TryParse(text, out int n) && n >= 0 && n <= max ? n :
            throw new ArgumentException($"Invalid review number: {text}");

    private static long Frame(string text, int hz)
    {
        string[] parts = text.Split(':');
        if (parts.Length != 2) throw new ArgumentException("Expected MM:SS");
        return (Number(parts[0], 1000000) * 60L + Number(parts[1], 59)) * hz;
    }

    internal static void Run(Options opts)
    {
        int round = Number(opts.Required("round"));
        string root = opts.PathOr("run", ".");
        string dir = Path.Combine(root, "review", $"round-{round}");
        string marker = Path.Combine(dir, "index.json");
        if (!File.Exists(marker))
            throw new ArgumentException("No verified review available. Use run --review on a public self-test.");
        var index = JsonSerializer.Deserialize<Index>(File.ReadAllBytes(marker), Program.Json);
        if (index is not { Version: 1 or 2, Hz: > 0, Status: "finished" or "timeout" } || index.Round != round)
            throw new InvalidDataException("Invalid review index");
        // A detached review bundle is sufficient. If the original match is still
        // present, reject a bundle accidentally copied from another round.
        string replay = Path.Combine(root, "replays", $"round-{round}.json");
        if (File.Exists(replay) && Digest(replay) != index.ReplaySha256)
            throw new InvalidDataException("The replay does not match the review");
        string? player = opts.Optional("player");
        if (player != null && !index.Coverage.ContainsKey(player)) throw new ArgumentException("Unknown player");
        var snapshots = Rows(dir, "snapshots", index.SnapshotsSha256);
        var orders = Rows(dir, "orders", index.OrdersSha256);
        object result;
        if (opts.Flag("events"))
            result = Events(index, Rows(dir, "events", index.EventsSha256 ??
                throw new ArgumentException("This review predates destruction events")), player, opts);
        else if (opts.Flag("orders"))
            result = Orders(index, orders, player, opts);
        else if (opts.Flag("stats"))
            result = Statistics(index, snapshots, orders, player);
        else if (opts.Flag("charts"))
            result = Charts(index, snapshots, player);
        else
            result = Snapshot(index, snapshots, player, opts, replay, Path.Combine(root, "engine", $"round-{round}.json"));
        opts.CheckUnused();
        Console.WriteLine(JsonSerializer.Serialize(result, Program.Json));
    }

    private static object Orders(Index index, IEnumerable<JsonObject> orders, string? player, Options opts)
    {
        long from = Frame(opts.Required("from"), index.Hz);
        long to = opts.Optional("to") is { } end ? Frame(end, index.Hz) : from + index.Hz * 10L;
        if (to <= from) throw new ArgumentException("--to must be later than --from");
        int offset = Number(opts.Optional("offset") ?? "0");
        int limit = Number(opts.Optional("limit") ?? "128", 512);
        if (limit == 0) throw new ArgumentException("--limit must be positive");
        string? kind = opts.Optional("kind");
        var rows = orders.TakeWhile(o => (long)o["issuedFrame"]! < to)
            .Where(o => (long)o["issuedFrame"]! >= from && (player == null || (string?)o["player"] == player)
                && (kind == null || (string?)o["kind"] == kind))
            .Skip(offset).Take(limit + 1).ToList();
        return new { fromFrame = from, toFrameExclusive = to, index.Hz, index.Frames, index.Coverage,
            orders = rows.Take(limit), nextOffset = rows.Count > limit ? (int?)(offset + limit) : null };
    }

    private static (int[]? Area, string? Category) Filters(Options opts)
    {
        var area = opts.Optional("area")?.Split(',').Select(s => Number(s, 65535)).ToArray();
        if (area != null && (area.Length != 4 || area[0] > area[2] || area[1] > area[3]))
            throw new ArgumentException("Expected --area x1,y1,x2,y2");
        string? category = opts.Optional("category");
        if (category is not (null or "vehicle" or "naval" or "infantry" or "aircraft" or "building"))
            throw new ArgumentException("Unknown category");
        return (area, category);
    }

    private static bool Inside(int[]? area, JsonNode o, int pos, int shift = 0) =>
        area == null || (int)o[pos]! >> shift >= area[0] && (int)o[pos]! >> shift <= area[2] &&
            (int)o[pos+1]! >> shift >= area[1] && (int)o[pos+1]! >> shift <= area[3];

    private static object Events(Index index, IEnumerable<JsonObject> events, string? player, Options opts)
    {
        long from = opts.Optional("from") is { } start ? Frame(start, index.Hz) : 0;
        long to = opts.Optional("to") is { } end ? Frame(end, index.Hz) : index.Frames + 1L;
        if (to <= from) throw new ArgumentException("--to must be later than --from");
        var (area, category) = Filters(opts);
        int offset = Number(opts.Optional("offset") ?? "0", int.MaxValue - 512);
        int limit = Number(opts.Optional("limit") ?? "128", 512);
        if (limit == 0) throw new ArgumentException("--limit must be positive");
        var rows = events.TakeWhile(o => (long)o["frame"]! < to)
            .Where(o => (long)o["frame"]! >= from && (player == null || (string?)o["player"] == player) &&
                (category == null || (string?)o["category"] == category) && Inside(area, o["cell"]!, 0))
            .Skip(offset).Take(limit + 1).ToList();
        return new { fromFrame = from, toFrameExclusive = to, index.Hz, index.Frames,
            events = rows.Take(limit), nextOffset = rows.Count > limit ? (int?)(offset + limit) : null };
    }

    private static JsonObject Exact(Index index, string replay, string room, long frame)
    {
        if (!File.Exists(replay) || !File.Exists(room) || index.RoomSha256 != Digest(room))
            throw new InvalidDataException("Unsampled frame requires the original v2 replay, room and matching host");
        var info = ProjectionHost.Start(replay, room);
        info.ArgumentList.Add("--review-frame");
        info.ArgumentList.Add(frame.ToString(System.Globalization.CultureInfo.InvariantCulture));
        using var process = Process.Start(info) ?? throw new InvalidDataException("Cannot start review host");
        var output = process.StandardOutput.ReadToEndAsync();
        if (!process.WaitForExit(600000))
        {
            process.Kill(entireProcessTree: true);
            throw new TimeoutException("Review verification timed out");
        }
        var lines = output.GetAwaiter().GetResult().Split(['\r','\n'], StringSplitOptions.RemoveEmptyEntries);
        string? sample = lines.SingleOrDefault(s => s.StartsWith("SNAPSHOT ", StringComparison.Ordinal));
        if (process.ExitCode != 0 || sample == null ||
            !lines[^1].EndsWith($" final_tick={index.Frames} hash={index.StateHash}", StringComparison.Ordinal))
            throw new InvalidDataException("Failed to verify the exact frame");
        var row = Parse(sample[9..]);
        if ((long)row["frame"]! != frame) throw new InvalidDataException("Unexpected snapshot frame");
        return row;
    }

    private static JsonObject Snapshot(Index index, IEnumerable<JsonObject> snapshots, string? player, Options opts,
                                       string replay, string room)
    {
        string? exact = opts.Optional("frame");
        string? time = exact == null ? opts.Required("time") : null;
        long target = exact != null ? Number(exact) : time == "end" ? index.Frames : Frame(time!, index.Hz);
        if (target > index.Frames) throw new ArgumentException("Time exceeds round duration. Use --time end.");
        var row = snapshots.TakeWhile(s => (long)s["frame"]! <= target).Last();
        if (exact != null && (long)row["frame"]! != target)
            row = Exact(index, replay, room, target);
        var (area, category) = Filters(opts);
        if (category != null) row.Remove("projectiles");
        else if (row["projectiles"] is JsonArray points)
        {
            for (int i = points.Count - 1; i >= 0; i--)
                if (!Inside(area, points[i]!, 0, 8)) points.RemoveAt(i);
            row["projectileUnitsPerCell"] = 256;
        }
        var players = row["players"]!.AsObject();
        foreach (var (key, data) in players.ToArray())
        {
            if (player != null && key != player) { players.Remove(key); continue; }
            var p = data!.AsObject();
            p.Remove("stats");
            var objects = p["objects"]!.AsArray();
            for (int i = objects.Count - 1; i >= 0; i--)
                if (!Inside(area, objects[i]!, 1) || category != null && (string?)objects[i]![5] != category)
                    objects.RemoveAt(i);
        }
        var resources = row["resources"]!.AsArray();
        if (category != null) row.Remove("resources");
        else if (area != null)
            for (int i = resources.Count - 1; i >= 0; i--)
                if (!Inside(area, resources[i]!, 0)) resources.RemoveAt(i);
        row["objectFields"] = new JsonArray("type", "x", "y", "healthPercent", "veterancy", "category");
        row["requestedFrame"] = target;
        return row;
    }

    private static object Statistics(Index index, IEnumerable<JsonObject> snapshots, IEnumerable<JsonObject> orders, string? player)
    {
        var counts = index.Coverage.Keys.ToDictionary(key => key, _ => 0);
        var supers = new Dictionary<string, int>();
        foreach (var order in orders)
        {
            string key = (string)order["player"]!;
            counts[key]++;
            if ((string?)order["kind"] == "superweapon") supers[key] = supers.GetValueOrDefault(key) + 1;
        }
        var players = new Dictionary<string, JsonObject>();
        double seconds = (double)index.Frames / index.Hz;
        JsonObject? opening = null, final = null;
        var peak = index.Coverage.Keys.ToDictionary(key => key, _ => 0);
        foreach (var snapshot in snapshots)
        {
            opening ??= snapshot;
            final = snapshot;
            foreach (var (key, data) in snapshot["players"]!.AsObject())
                peak[key] = Math.Max(peak[key], (int)data!["stats"]!["units"]!);
        }
        if (final == null || opening == null) throw new InvalidDataException("Empty snapshots");
        foreach (var (key, data) in final["players"]!.AsObject())
        {
            if (player != null && key != player) continue;
            var stats = data!["stats"]!.AsObject();
            stats["credits"] = (int)data["credits"]!;
            stats["peakSampledUnits"] = peak[key];
            stats["netInflows"] = NetInflows(opening["players"]![key]!, data);
            stats["orderCoverage"] = index.Coverage[key];
            if (index.Coverage[key] == "arena")
            {
                stats["orders"] = counts[key];
                stats["superweaponOrders"] = supers.GetValueOrDefault(key);
                if (seconds > 0) stats["apm"] = Math.Round(counts[key] * 60 / seconds, 2);
            }
            players.Add(key, stats);
        }
        return new { index.Status, index.Winners, index.Hz, index.Frames, durationSeconds = seconds, players };
    }

    // Includes refunds, transfers and other adjustments. This is not ore mined.
    private static long NetInflows(JsonNode start, JsonNode current) =>
        (long)current["credits"]! - (long)start["credits"]! +
        (long)current["stats"]!["spent"]! - (long)start["stats"]!["spent"]!;

    private static object Charts(Index index, IEnumerable<JsonObject> snapshots, string? player)
    {
        JsonObject? opening = null;
        var samples = new List<object>();
        foreach (var row in snapshots)
        {
            opening ??= row;
            int frame = (int)row["frame"]!;
            if (frame != index.Frames && frame % (30 * index.Hz) != 0) continue;
            var players = new Dictionary<string, object>();
            foreach (var (key, data) in row["players"]!.AsObject())
            {
                if (player != null && player != key) continue;
                var s = data!["stats"]!;
                players.Add(key, new { credits = data["credits"], spent = s["spent"],
                    netInflows = NetInflows(opening["players"]![key]!, data),
                    unitValue = s["unitValue"], buildingValue = s["buildingValue"],
                    unitsKilled = s["unitsKilled"], unitsLost = s["unitsLost"],
                    buildingsKilled = s["buildingsKilled"], buildingsLost = s["buildingsLost"] });
            }
            samples.Add(new { frame, players });
        }
        return new { index.Hz, samples };
    }
}
