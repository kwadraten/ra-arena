using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;
using RaArena.Mixed;

namespace RaArenaElo;

// An isolated double round robin. The normal scheduler and its state directory
// are never opened here. Only a complete season publishes a qualification or ratings.
internal static class MixedSeason
{
    internal static async Task<int> RunAsync(string[] args)
    {
        try
        {
            if (args is not ["--mixed-config", _, "--out", _] and
                not ["--mixed-config", _, "--out", _, "--ranked-mixed", _])
                throw new ArgumentException("Usage: --mixed-config FILE --out NEW_DIR [--ranked-mixed QUALIFICATION]");
            string policy = Path.GetFullPath(args[1]), output = Path.GetFullPath(args[3]);
            string? qualification = args.Length == 6 ? Path.GetFullPath(args[5]) : null;
            var p = Policy.Load(policy, qualification);
            if (qualification is not null)
                VerifyArchive(p, Path.GetDirectoryName(qualification)!);
            if (Directory.Exists(output) || File.Exists(output))
                throw new ArgumentException("Mixed season requires a new output directory");
            foreach (var e in p.Entrants)
                if (e.Kind == "cpp" && !CppStaging.TryValidate(e.Name, e.Directory, out string? error))
                    throw new InvalidDataException(error);
            Directory.CreateDirectory(output);
            string snapshot = Path.Combine(output, "policy.json");
            File.Copy(policy, snapshot);
            if (Policy.Hash(snapshot) != p.Id) throw new InvalidDataException("Mixed policy changed during startup");
            var state = new EloState();
            var results = new List<object>();
            var table = new QualificationTable();
            for (int i = 0; i < p.Entrants.Length; i++)
            for (int j = i + 1; j < p.Entrants.Length; j++)
            {
                int seed = RandomNumberGenerator.GetInt32(1, int.MaxValue);
                foreach (var (a, b) in new[] { (i, j), (j, i) })
                {
                    Entrant[] seats = [p.Entrants[a], p.Entrants[b]];
                    string folder = Path.Combine(output, $"match-{results.Count + 1:D4}");
                    var row = await PlayAsync(p, snapshot, qualification, folder, seed, seats);
                    string[] bots = [seats[0].Name, seats[1].Name];
                    string? winner = row.GetProperty("winner").GetString() switch
                    {
                        "p1" => bots[0], "p2" => bots[1], null => null,
                        _ => throw new InvalidDataException("Unknown winner seat")
                    };
                    string status = row.GetProperty("status").GetString()!;
                    var frames = row.GetProperty("frames").Deserialize<int[]>()!;
                    var winners = new HashSet<string>();
                    if (winner is not null) winners.Add(winner);
                    var rating = p.Ranked ? EloCalculator.ApplyMatch(state, bots, winners, frames,
                        new HashSet<int>(), status, true, 1500, 32) : null;
                    if (!p.Ranked)
                        for (int seat = 0; seat < bots.Length; seat++)
                            table.Add(results.Count + 1, [bots[seat]], $"p{seat + 1}", null,
                                winner is null ? null : winner == bots[seat], status == "timeout");
                    results.Add(new { bots, seed, winner, status, frames, rating,
                        stateHash = row.GetProperty("stateHash").GetString(),
                        replaySha256 = Policy.Hash(Path.Combine(folder, "run", "replays", "round-1.json")) });
                }
            }
            var report = new { policySha256 = p.Id, p.GameMode, p.MapSha256, p.RulesHash, p.Ranked,
                p.QualificationSha256, results, standings = state.Bots.Values.OrderByDescending(x => x.Elo) };
            Publish(output, "season.json", report);
            if (!p.Ranked)
            {
                var proof = p.Proof(output);
                VerifyArchive(p, output);
                Publish(output, "qualification-table.json", table.Report(p.GameMode, p.MapSha256, p.RulesHash,
                    p.ForcedOptionsSha256, p.Version, p.Id, "paired"));
                Publish(output, "qualification.json", proof);
            }
            Console.WriteLine($"Verified {results.Count} mixed rounds. Ranked={p.Ranked}");
            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"Mixed season rejected: {ex.Message}");
            return 1;
        }
    }

    // Check the archived bytes once per season, before any rated match.
    private static void VerifyArchive(Policy p, string folder)
    {
        using var file = File.OpenRead(Path.Combine(folder, "season.json"));
        using var report = JsonDocument.Parse(file);
        int i = 0;
        foreach (var row in report.RootElement.GetProperty("results").EnumerateArray())
        {
            string run = Path.Combine(folder, $"match-{++i:D4}", "run");
            string replay = Path.Combine(run, "replays", "round-1.json");
            var result = JsonSerializer.Deserialize<JsonElement>(File.ReadLines(Path.Combine(run, "results.jsonl")).Single());
            var manifest = JsonSerializer.Deserialize<JsonElement>(File.ReadAllBytes(Path.Combine(run, "manifest.json")));
            var bots = result.GetProperty("bots");
            var seats = row.GetProperty("bots");
            string? winner = result.GetProperty("winner").GetString();
            if (bots.GetProperty("p1").GetString() != seats[0].GetString() ||
                bots.GetProperty("p2").GetString() != seats[1].GetString() ||
                (winner is null ? null : bots.GetProperty(winner).GetString()) != row.GetProperty("winner").GetString() ||
                manifest.GetProperty("mixedPolicySha256").GetString() != p.Id ||
                result.GetProperty("ranked").GetBoolean() ||
                result.GetProperty("status").GetString() != row.GetProperty("status").GetString() ||
                result.GetProperty("stateHash").GetString() != row.GetProperty("stateHash").GetString() ||
                result.GetProperty("seed").GetInt32() != row.GetProperty("seed").GetInt32() ||
                Policy.Hash(replay) != row.GetProperty("replaySha256").GetString())
                throw new InvalidDataException("Mixed qualification archive differs from verified season");
        }
    }

    private static void Publish(string folder, string name, object value)
    {
        string path = Path.Combine(folder, name);
        using (var file = new FileStream(path + ".tmp", FileMode.CreateNew, FileAccess.Write))
            JsonSerializer.Serialize(file, value, Policy.Json);
        File.Move(path + ".tmp", path);
    }

    private static async Task<JsonElement> PlayAsync(Policy p, string policy, string? qualification,
        string folder, int seed, Entrant[] seats)
    {
        Directory.CreateDirectory(folder);
        string config = Path.Combine(folder, "match.json"), output = Path.Combine(folder, "run");
        var room = new
        {
            rules = "full", p.GameMode, p.Map, p.MaxFrames, p.UnitCount, p.StartingCredits, p.McvRedeploy,
            p.Superweapons, botMs = RaArena.CompetitionLimits.Clock.BotCpuMs, workerMemoryMb = RaArena.CompetitionLimits.WorkerMemoryMb,
            intervalFrames = RaArena.CompetitionLimits.IntervalFrames, seed, scenarioSeed = seed,
            bots = seats.ToDictionary(e => e.Name, e => new { e.Kind, path = e.Input, e.Sha256,
                receiptSha256 = e.Kind == "wasm" ? e.ReceiptSha256 : null }),
            lineup = seats.Select((e, i) => new { bot = e.Name, e.Side, waypoint = p.Waypoints[i] })
        };
        File.WriteAllText(config, JsonSerializer.Serialize(room, Policy.Json));
        var info = new ProcessStartInfo(p.Arena)
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true, RedirectStandardOutput = true
        };
        foreach (var arg in new[] { "run", "--config", config, "--out", output, "--trace", "none",
            "--vera-host", p.Host, "--game", p.Game, "--mixed-policy", policy })
            info.ArgumentList.Add(arg);
        if (qualification is not null)
        {
            info.ArgumentList.Add("--ranked-mixed");
            info.ArgumentList.Add(qualification);
        }
        using var process = Process.Start(info) ?? throw new InvalidDataException("Arena process failed");
        var stdout = process.StandardOutput.ReadToEndAsync();
        var stderr = process.StandardError.ReadToEndAsync();
        await process.WaitForExitAsync();
        await File.WriteAllTextAsync(Path.Combine(folder, "arena.stdout.log"), await stdout);
        await File.WriteAllTextAsync(Path.Combine(folder, "arena.stderr.log"), await stderr);
        if (process.ExitCode is not (0 or 2))
            throw new InvalidDataException($"Arena rejected {Path.GetFileName(folder)}: {(await stderr).Trim()}");
        var row = JsonSerializer.Deserialize<JsonElement>(File.ReadLines(Path.Combine(output, "results.jsonl")).Single());
        var m = JsonSerializer.Deserialize<JsonElement>(File.ReadAllBytes(Path.Combine(output, "manifest.json")));
        ArenaRunner.CheckLimits(m, p.MaxFrames, 2);
        if (m.GetProperty("mixedPolicySha256").GetString() != p.Id ||
            m.GetProperty("mixedQualificationSha256").GetString() != p.QualificationSha256 ||
            m.GetProperty("mapSha256").GetString() != p.MapSha256 ||
            m.GetProperty("forcedOptionsSha256").GetString() != p.ForcedOptionsSha256 ||
            m.GetProperty("selectedMode").GetProperty("id").GetString() != p.GameMode ||
            m.GetProperty("roundHashes").GetProperty("1").GetProperty("rulesHash").GetString() != p.RulesHash ||
            m.GetProperty("ranked").GetBoolean() != p.Ranked || row.GetProperty("ranked").GetBoolean() != p.Ranked ||
            row.GetProperty("seed").GetInt32() != seed || row.GetProperty("timingMode").GetString() != "lockstep" ||
            row.GetProperty("status").GetString() != (process.ExitCode == 2 ? "timeout" : "finished") ||
            row.GetProperty("faults").ValueKind != JsonValueKind.Null ||
            row.GetProperty("timingFault").ValueKind != JsonValueKind.Null ||
            !File.Exists(Path.Combine(output, "replays", "round-1.json")))
            throw new InvalidDataException("Mixed result does not match requested season");
        for (int i = 0; i < 2; i++)
        {
            var e = seats[i];
            string key = $"p{i + 1}";
            var bot = m.GetProperty("bots").GetProperty(e.Name);
            if (row.GetProperty("bots").GetProperty(key).GetString() != e.Name ||
                row.GetProperty("waypoints").GetProperty(key).GetInt32() != p.Waypoints[i] ||
                row.GetProperty("botWorkers")[i].GetString() != e.Worker ||
                bot.GetProperty("sha256").GetString() != e.Sha256 || bot.GetProperty("toolchain").GetString() != e.Toolchain ||
                bot.GetProperty("workerKind").GetString() != e.Worker ||
                bot.GetProperty("receiptSha256").GetString() != e.ReceiptSha256 ||
                e.Kind == "wasm" && bot.GetProperty("workerSha256").GetString() != p.WorkerSha256)
                throw new InvalidDataException("Mixed artifact or seat changed");
        }
        return row;
    }
}
