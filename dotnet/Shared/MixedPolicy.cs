using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena.Mixed;

// Only the organizer supplies these files. A receipt identifies bytes, not their origin.
internal sealed record Entrant(string Name, string Kind, string Directory, [property: JsonRequired] int Side,
    string Sha256, string ReceiptSha256, string Toolchain)
{
    internal string Input => Kind == "cpp" ? Directory : Path.Combine(Directory, "bot.wasm");
    internal string Worker => Kind == "cpp" ? "cpp-appcontainer" : "wasmtime-appcontainer";

    internal void Validate()
    {
        if (Name is not { Length: >= 1 and <= 32 } || Name.Any(c => !char.IsAsciiLetterOrDigit(c) && c != '-' && c != '_') ||
            Kind is not ("cpp" or "wasm") || !Path.IsPathFullyQualified(Directory) ||
            Side is < 0 or > 9 || string.IsNullOrWhiteSpace(Toolchain) ||
            Kind == "cpp" && !Toolchain.StartsWith("msvc-", StringComparison.Ordinal) ||
            !Policy.Digest(Sha256) || !Policy.Digest(ReceiptSha256))
            throw new InvalidDataException("Invalid mixed entrant or missing build pins");
        if (Policy.Hash(Path.Combine(Directory, "build.json")) != ReceiptSha256 ||
            Policy.Hash(Path.Combine(Directory, Kind == "cpp" ? "bot.exe" : "bot.wasm")) != Sha256)
            throw new InvalidDataException($"Mixed build or receipt changed for {Name}");
    }
}

internal sealed record Policy(int Version, string GameMode, string Map, string MapSha256,
    string RulesHash, string ForcedOptionsSha256, string Host, string HostSha256, string Game,
    string Arena, string ArenaSha256, string ArenaDllSha256, string WorkerSha256, int[] Waypoints, int MaxFrames,
    [property: JsonRequired] int UnitCount, int StartingCredits,
    [property: JsonRequired] bool McvRedeploy, [property: JsonRequired] bool Superweapons, Entrant[] Entrants)
{
    [JsonIgnore] internal string Id { get; private set; } = "";
    [JsonIgnore] internal bool Ranked { get; private set; }
    [JsonIgnore] internal string? QualificationSha256 { get; private set; }

    internal static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow
    };

    internal static string Hash(string path)
    {
        using var file = File.OpenRead(path);
        return Convert.ToHexString(SHA256.HashData(file)).ToLowerInvariant();
    }

    internal static bool Digest(string? hash, int size = 64) => hash?.Length == size &&
        hash.All(c => char.IsAsciiHexDigit(c) && !char.IsUpper(c));

    private static T Read<T>(string path, out string hash) where T : class
    {
        using var file = File.OpenRead(path);
        if (file.Length > 1 << 20) throw new InvalidDataException("Mixed policy file exceeds 1 MiB");
        byte[] data = new byte[file.Length];
        file.ReadExactly(data);
        hash = Convert.ToHexString(SHA256.HashData(data)).ToLowerInvariant();
        using var doc = JsonDocument.Parse(data);
        CheckKeys(doc.RootElement);
        return doc.RootElement.Deserialize<T>(Json) ?? throw new InvalidDataException("Missing mixed policy");
    }

    private static void CheckKeys(JsonElement value)
    {
        if (value.ValueKind == JsonValueKind.Array)
            foreach (var item in value.EnumerateArray()) CheckKeys(item);
        if (value.ValueKind != JsonValueKind.Object) return;
        var keys = new HashSet<string>(StringComparer.Ordinal);
        foreach (var property in value.EnumerateObject())
        {
            if (!keys.Add(property.Name)) throw new InvalidDataException("Duplicate mixed policy key");
            CheckKeys(property.Value);
        }
    }

    internal static Policy Load(string path, string? qualification)
    {
        var p = Read<Policy>(path, out string id);
        p.Id = id;
        if (!OperatingSystem.IsWindows() || !Environment.Is64BitProcess || p.Version != 1 ||
            p.GameMode is not ("yr:battle" or "yr:duel" or "yr:meatgrind" or "yr:navalwar") ||
            string.IsNullOrWhiteSpace(p.Map) || !Digest(p.MapSha256) || !Digest(p.RulesHash, 16) ||
            !Digest(p.ForcedOptionsSha256) || !Digest(p.HostSha256) || !Digest(p.ArenaDllSha256) ||
            !Digest(p.WorkerSha256) || p.Waypoints is not [var a, var b] || a == b ||
            p.Waypoints.Any(x => x is < 0 or > 7) || p.MaxFrames is < 30 or > 216000 ||
            p.UnitCount is < 0 or > 10 || p.StartingCredits is < 1000 or > 100000 ||
            p.Entrants is not { Length: >= 2 and <= 64 } || p.Entrants.Any(e => e is null) ||
            p.Entrants.Select(e => e.Name).Distinct(StringComparer.OrdinalIgnoreCase).Count() != p.Entrants.Length ||
            !Path.IsPathFullyQualified(p.Host) || !Path.IsPathFullyQualified(p.Game) || !Path.IsPathFullyQualified(p.Arena) ||
            !Path.GetFileName(p.Arena).Equals("RaArena.exe", StringComparison.OrdinalIgnoreCase) ||
            Hash(p.Host) != p.HostSha256 || Hash(p.Arena) != p.ArenaSha256 ||
            Hash(Path.ChangeExtension(p.Arena, ".dll")) != p.ArenaDllSha256)
            throw new InvalidDataException("Invalid mixed policy, platform or engine identity");
        foreach (var entrant in p.Entrants) entrant.Validate();
        if (p.Entrants.GroupBy(e => e.Kind).Any(g => g.Select(e => e.Toolchain).Distinct().Count() != 1))
            throw new InvalidDataException("Mixed entrants require one toolchain per language");
        if (qualification is not null)
        {
            var evidence = Read<Qualification>(qualification, out string digest);
            string folder = Path.GetDirectoryName(Path.GetFullPath(qualification))!;
            if (evidence != p.Proof(folder))
                throw new InvalidDataException("Qualification does not match policy and verified season");
            p.Ranked = true;
            p.QualificationSha256 = digest;
        }
        return p;
    }

    // The organizer retains the unranked season alongside this receipt. A frame
    // cap exercises the runtime, but cannot alone demonstrate a normal ending.
    internal Qualification Proof(string folder)
    {
        string path = Path.Combine(folder, "season.json");
        using var stream = File.OpenRead(path);
        if (stream.Length > 8 << 20) throw new InvalidDataException("Oversized mixed season report");
        string fingerprint = Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
        stream.Position = 0;
        using var report = JsonDocument.Parse(stream);
        var root = report.RootElement;
        var rows = root.GetProperty("results");
        int count = Entrants.Length * (Entrants.Length - 1);
        if (root.GetProperty("ranked").GetBoolean() || root.GetProperty("policySha256").GetString() != Id ||
            root.GetProperty("gameMode").GetString() != GameMode || root.GetProperty("mapSha256").GetString() != MapSha256 ||
            root.GetProperty("rulesHash").GetString() != RulesHash || rows.GetArrayLength() != count)
            throw new InvalidDataException("Mixed season is incomplete or belongs to another policy");
        int index = 0;
        bool terminal = false;
        for (int i = 0; i < Entrants.Length; i++)
        for (int j = i + 1; j < Entrants.Length; j++)
        {
            int seed = rows[index].GetProperty("seed").GetInt32();
            foreach (var (a, b) in new[] { (i, j), (j, i) })
            {
                var row = rows[index++];
                var seats = row.GetProperty("bots");
                string? status = row.GetProperty("status").GetString();
                if (seats.GetArrayLength() != 2 || seats[0].GetString() != Entrants[a].Name ||
                    seats[1].GetString() != Entrants[b].Name || row.GetProperty("seed").GetInt32() != seed ||
                    status is not ("finished" or "timeout") || !Digest(row.GetProperty("stateHash").GetString(), 16) ||
                    !Digest(row.GetProperty("replaySha256").GetString()))
                    throw new InvalidDataException("Missing or inconsistent mixed seat reversal");
                terminal |= status == "finished" && Entrants[a].Kind != Entrants[b].Kind;
            }
        }
        if (!terminal) throw new InvalidDataException("Mixed qualification requires a verified cross-language terminal");
        return new(1, Id, GameMode, MapSha256, RulesHash, count, fingerprint);
    }
}

internal sealed record Qualification(int Version, string PolicySha256, string GameMode, string MapSha256,
    string RulesHash, int VerifiedRounds, string SeasonSha256);
