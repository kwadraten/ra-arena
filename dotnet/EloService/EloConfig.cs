using System.Text.Json;

namespace RaArenaElo;

public sealed class EloConfig
{
    public string DataDir { get; set; } = "elo-data";
    // Organizer-controlled staging root for official C++ bots (bot.json +
    // schemaVersion 1 win-x64 build.json + matching native bot.exe). Existing
    // configs keep working by pointing botsDir at their staging root; unbuilt
    // source trees and bare executables are rejected by discovery.
    public string BotsDir { get; set; } = "runtime/cpp-bots";
    // Official Elo input is opt-in: must be exactly "cpp". A config written for
    // an older format (missing or other value) is rejected loudly instead of being
    // silently re-interpreted as a C++ staging root.
    public string? BotKind { get; set; }
    public string? ArenaExe { get; set; }
    public string Mode { get; set; } = "1v1"; // "1v1" (round-robin) or "ffa"
    public int SeatsPerMatch { get; set; } = 2;
    public bool MatchMapCapacity { get; set; }
    public bool LongTermLadder { get; set; }
    public string? Map { get; set; }
    public List<string> Maps { get; set; } = ["ice", "hail-mary", "egypt", "dune"];
    public string Rules { get; set; } = "full";
    public bool ShortGame { get; set; } = true;
    public bool McvRedeploy { get; set; } = true;
    public bool Shroud { get; set; } = true;
    public bool FogOfWar { get; set; }
    public bool BuildOffAlly { get; set; } = true;
    public bool Crates { get; set; }
    public List<bool> SuperweaponsPool { get; set; } = [false, true];
    public List<int> UnitCountPool { get; set; } = [0, 10];
    public int StartingCredits { get; set; } = 10000;
    public List<int> StartingCreditsPool { get; set; } = [5000, 10000, 20000];
    public List<string> GameModePool { get; set; } = [];
    public Dictionary<string, string> MapModes { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    public int MaxGameMinutes { get; set; } = 35;
    public int? MaxFrames { get; set; }
    public int IntervalFrames { get; set; } = RaArena.CompetitionLimits.IntervalFrames;
    public int BotMs { get; set; } = RaArena.CompetitionLimits.Clock.BotCpuMs;
    public int BotWallMs { get; set; } = RaArena.CompetitionLimits.Clock.BotWallMs;
    public int WorkerMemoryMb { get; set; } = RaArena.CompetitionLimits.WorkerMemoryMb;
    public int RayonThreads { get; set; } = 2;
    public int ParallelMatches { get; set; } = 1;
    public double InitialElo { get; set; } = 1500.0;
    public double KFactor { get; set; } = 32.0;
    public int SnapshotIntervalMinutes { get; set; } = 60;
    public int SnapshotEveryMatches { get; set; } = 10;
    public string? HttpPrefix { get; set; } = "http://localhost:8090/";
    public List<string> BotAllowlist { get; set; } = [];
    public List<string> BotDenylist { get; set; } = [];

    public IReadOnlyList<string> ResolveMaps()
    {
        if (Maps.Count > 0)
            return Maps.Where(m => !string.IsNullOrWhiteSpace(m)).ToList();
        if (!string.IsNullOrWhiteSpace(Map))
            return [Map!];
        return ["ice", "hail-mary", "egypt", "dune"];
    }

    public IReadOnlyList<bool> ResolveSuperweaponsPool() =>
        SuperweaponsPool.Count > 0 ? SuperweaponsPool : [false, true];

    public IReadOnlyList<int> ResolveUnitCountPool() =>
        UnitCountPool.Count > 0 ? UnitCountPool : [0, 10];

    public IReadOnlyList<int> ResolveStartingCreditsPool() =>
        StartingCreditsPool.Count > 0 ? StartingCreditsPool : [StartingCredits];

    public string? SampleGameMode(Random rng)
    {
        var modes = GameModePool.Where(m => !string.IsNullOrWhiteSpace(m)).ToList();
        return modes.Count > 0 ? modes[rng.Next(modes.Count)] : null;
    }

    public IEnumerable<string> PublicMaps() => LongTermLadder ? LadderMaps.Public.Keys : ResolveMaps();
    public string MapSummary() => string.Join(",", PublicMaps());

    public static EloConfig LoadOrDefault(string? path)
    {
        if (string.IsNullOrWhiteSpace(path) || !File.Exists(path))
            return new EloConfig();
        string json = File.ReadAllText(path);
        return JsonSerializer.Deserialize<EloConfig>(json, EloJson.Options)
               ?? throw new InvalidDataException($"Invalid config JSON: {path}");
    }
}

public static class EloJson
{
    public static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        WriteIndented = true,
    };

    public static readonly JsonSerializerOptions CompactOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        WriteIndented = false,
    };
}

public sealed class BotRating
{
    public string Bot { get; set; } = "";
    public double Elo { get; set; } = 1500.0;
    public int Matches { get; set; }
    public int Wins { get; set; }
    public int Draws { get; set; }
    public int Losses { get; set; }
    public int Invalid { get; set; }
    public int ScoredMatches { get; set; }
    public double TotalKillScore { get; set; }
    public double TotalSurvivalScore { get; set; }
    public double TotalEndgameScore { get; set; }
    public double AvgKillScore => ScoredMatches > 0 ? Math.Round(TotalKillScore / ScoredMatches, 1) : 0.0;
    public double AvgSurvivalScore => ScoredMatches > 0 ? Math.Round(TotalSurvivalScore / ScoredMatches, 1) : 0.0;
    public double AvgTotalScore => ScoredMatches > 0 ? Math.Round(TotalEndgameScore / ScoredMatches, 1) : 0.0;
    public DateTimeOffset LastMatchAt { get; set; } = DateTimeOffset.MinValue;
}

public sealed class SeatScoreRecord
{
    public double KillScore { get; set; }
    public double SurvivalScore { get; set; }
    public double TotalScore { get; set; }
    public long BuildingValue { get; set; }
    public long UnitValue { get; set; }
    public double VeteranBonus { get; set; }
}

public sealed class EloState
{
    public int CurrentEpoch { get; set; }
    public int TotalMatches { get; set; }
    public int MatchesSinceSnapshot { get; set; }
    public DateTimeOffset LastSnapshotAt { get; set; } = DateTimeOffset.UtcNow;
    public Dictionary<string, BotRating> Bots { get; set; } = new(StringComparer.Ordinal);
    public Dictionary<string, BotRating> StandardBots { get; set; } = new(StringComparer.Ordinal);
    public Dictionary<string, BotRating> NavalBots { get; set; } = new(StringComparer.Ordinal);
    public Dictionary<string, int> PairCounts { get; set; } = new(StringComparer.Ordinal);

    public static string PairKey(string a, string b) =>
        string.CompareOrdinal(a, b) <= 0 ? $"{a}|{b}" : $"{b}|{a}";
}

public sealed class MatchRecord
{
    [System.Text.Json.Serialization.JsonIgnore(Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull)]
    public int[]? Waypoints { get; set; }
    public string MatchId { get; set; } = "";
    public DateTimeOffset Timestamp { get; set; }
    public string Mode { get; set; } = "";
    public string? GameMode { get; set; }
    public string ModeCategory { get; set; } = "standard";
    public string Map { get; set; } = "";
    public int Seed { get; set; }
    public bool ShortGame { get; set; } = true;
    public bool McvRedeploy { get; set; } = true;
    public bool BuildOffAlly { get; set; } = true;
    public bool Superweapons { get; set; }
    public int UnitCount { get; set; }
    public int StartingCredits { get; set; } = 10000;
    public string Status { get; set; } = "";
    public bool Ranked { get; set; }
    public string? Reason { get; set; }
    public string? StateHash { get; set; }
    public int GameTimeFrames { get; set; }
    public double GameTimeSeconds { get; set; }
    public double WallSeconds { get; set; }
    public List<string> Participants { get; set; } = [];
    public List<string> Winners { get; set; } = [];
    public List<SeatScoreRecord>? EndgameScores { get; set; }
    public Dictionary<string, double> EloBefore { get; set; } = new(StringComparer.Ordinal);
    public Dictionary<string, double> EloAfter { get; set; } = new(StringComparer.Ordinal);
    public Dictionary<string, double> EloDelta { get; set; } = new(StringComparer.Ordinal);
    public string? ReplayPath { get; set; }
    public long ReplayBytes { get; set; }
}

public sealed class SnapshotEntry
{
    public int Rank { get; set; }
    public int? PrevRank { get; set; }
    public int? RankDelta { get; set; }
    public bool IsNew { get; set; }
    public string Bot { get; set; } = "";
    public double Elo { get; set; }
    public double EloDelta { get; set; }
    public int Matches { get; set; }
    public int PeriodMatches { get; set; }
    public int Wins { get; set; }
    public int PeriodWins { get; set; }
    public int Draws { get; set; }
    public int Losses { get; set; }
    public string? HighlightWinMatchId { get; set; }
    public string? HighlightWinReplay { get; set; }
    public string? HighlightLossMatchId { get; set; }
    public string? HighlightLossReplay { get; set; }
}

public sealed class LeaderboardSnapshot
{
    public int Epoch { get; set; }
    public DateTimeOffset CreatedAt { get; set; }
    public DateTimeOffset PeriodStart { get; set; }
    public int PeriodMatchCount { get; set; }
    public int TotalMatchCount { get; set; }
    public string Mode { get; set; } = "";
    public string? GameMode { get; set; }
    public string ModeCategory { get; set; } = "standard";
    public string Map { get; set; } = "";
    public List<string> Maps { get; set; } = [];
    public List<SnapshotEntry> Rankings { get; set; } = [];
}
