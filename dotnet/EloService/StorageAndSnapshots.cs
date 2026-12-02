using System.IO.Compression;
using System.Text;
using System.Text.Json;

namespace RaArenaElo;

public sealed class EloStorage
{
    public string DataDir { get; }
    public string StatePath { get; }
    public string MatchesPath { get; }
    public string ReplaysDir { get; }
    public string SnapshotsDir { get; }

    private readonly object _gate = new();

    public EloStorage(string dataDir)
    {
        DataDir = Path.GetFullPath(dataDir);
        StatePath = Path.Combine(DataDir, "state.json");
        MatchesPath = Path.Combine(DataDir, "matches.jsonl");
        ReplaysDir = Path.Combine(DataDir, "replays");
        SnapshotsDir = Path.Combine(DataDir, "snapshots");

        Directory.CreateDirectory(DataDir);
        Directory.CreateDirectory(ReplaysDir);
        Directory.CreateDirectory(SnapshotsDir);
    }

    public EloState LoadState()
    {
        lock (_gate)
        {
            if (!File.Exists(StatePath))
                return new EloState { LastSnapshotAt = DateTimeOffset.UtcNow };
            string json = File.ReadAllText(StatePath, Encoding.UTF8);
            return JsonSerializer.Deserialize<EloState>(json, EloJson.Options)
                   ?? new EloState { LastSnapshotAt = DateTimeOffset.UtcNow };
        }
    }

    public void SaveState(EloState state)
    {
        lock (_gate)
        {
            string tmp = StatePath + ".tmp";
            File.WriteAllText(tmp, JsonSerializer.Serialize(state, EloJson.Options), new UTF8Encoding(false));
            File.Move(tmp, StatePath, overwrite: true);
        }
    }

    public void AppendMatch(MatchRecord record)
    {
        lock (_gate)
        {
            string line = JsonSerializer.Serialize(record, EloJson.CompactOptions) + Environment.NewLine;
            File.AppendAllText(MatchesPath, line, new UTF8Encoding(false));
        }
    }

    public List<MatchRecord> ReadRecentMatches(int limit)
    {
        lock (_gate)
        {
            if (!File.Exists(MatchesPath)) return [];
            var lines = File.ReadLines(MatchesPath, Encoding.UTF8)
                .Where(l => !string.IsNullOrWhiteSpace(l))
                .TakeLast(Math.Max(1, limit))
                .Reverse();
            var list = new List<MatchRecord>();
            foreach (string line in lines)
            {
                var item = JsonSerializer.Deserialize<MatchRecord>(line, EloJson.Options);
                if (item is not null) list.Add(item);
            }
            return list;
        }
    }

    public List<MatchRecord> ReadMatchesSince(DateTimeOffset since)
    {
        lock (_gate)
        {
            if (!File.Exists(MatchesPath)) return [];
            var list = new List<MatchRecord>();
            foreach (string line in File.ReadLines(MatchesPath, Encoding.UTF8))
            {
                if (string.IsNullOrWhiteSpace(line)) continue;
                var item = JsonSerializer.Deserialize<MatchRecord>(line, EloJson.Options);
                if (item is not null && item.Timestamp > since) list.Add(item);
            }
            return list;
        }
    }

    public (string? RelativePath, long Bytes) ArchiveReplayGzip(string matchId, string? sourceReplayJson)
    {
        if (string.IsNullOrWhiteSpace(sourceReplayJson) || !File.Exists(sourceReplayJson))
            return (null, 0);

        string fileName = $"{matchId}.json.gz";
        string destPath = Path.Combine(ReplaysDir, fileName);
        using (var input = File.OpenRead(sourceReplayJson))
        using (var output = File.Create(destPath))
        using (var gzip = new GZipStream(output, CompressionLevel.Optimal))
        {
            input.CopyTo(gzip);
        }
        long len = new FileInfo(destPath).Length;
        return ($"replays/{fileName}", len);
    }

    public string? ResolveReplayFile(string matchId)
    {
        if (string.IsNullOrWhiteSpace(matchId) || matchId.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
            return null;
        string path = Path.Combine(ReplaysDir, $"{matchId}.json.gz");
        return File.Exists(path) ? path : null;
    }

    public LeaderboardSnapshot? LoadLatestSnapshot()
    {
        lock (_gate)
        {
            string latest = Path.Combine(SnapshotsDir, "latest.json");
            if (!File.Exists(latest)) return null;
            return JsonSerializer.Deserialize<LeaderboardSnapshot>(File.ReadAllText(latest, Encoding.UTF8), EloJson.Options);
        }
    }

    public LeaderboardSnapshot? LoadSnapshot(int epoch)
    {
        lock (_gate)
        {
            string file = Path.Combine(SnapshotsDir, $"epoch-{epoch:D6}.json");
            if (!File.Exists(file)) return null;
            return JsonSerializer.Deserialize<LeaderboardSnapshot>(File.ReadAllText(file, Encoding.UTF8), EloJson.Options);
        }
    }

    public List<object> ListSnapshotIndex()
    {
        lock (_gate)
        {
            string index = Path.Combine(SnapshotsDir, "index.json");
            if (!File.Exists(index)) return [];
            return JsonSerializer.Deserialize<List<object>>(File.ReadAllText(index, Encoding.UTF8), EloJson.Options) ?? [];
        }
    }

    public LeaderboardSnapshot CreateSnapshot(EloState state, EloConfig config)
    {
        lock (_gate)
        {
            var prev = LoadLatestSnapshot();
            var prevByBot = prev?.Rankings.ToDictionary(r => r.Bot, StringComparer.Ordinal)
                            ?? new Dictionary<string, SnapshotEntry>(StringComparer.Ordinal);
            DateTimeOffset periodStart = prev?.CreatedAt ?? DateTimeOffset.MinValue;
            var periodMatches = ReadMatchesSince(periodStart);
            var now = DateTimeOffset.UtcNow;

            int nextEpoch = state.CurrentEpoch + 1;
            var sorted = state.Bots.Values
                .OrderByDescending(b => b.Elo)
                .ThenByDescending(b => b.Wins)
                .ThenBy(b => b.Bot, StringComparer.Ordinal)
                .ToList();

            var entries = new List<SnapshotEntry>(sorted.Count);
            for (int i = 0; i < sorted.Count; i++)
            {
                var bot = sorted[i];
                int rank = i + 1;
                prevByBot.TryGetValue(bot.Bot, out var prevEntry);

                var botPeriodMatches = periodMatches
                    .Where(m => m.Ranked && m.Participants.Contains(bot.Bot, StringComparer.Ordinal))
                    .ToList();

                MatchRecord? bestWin = botPeriodMatches
                    .Where(m => m.EloDelta.TryGetValue(bot.Bot, out double d) && d > 0)
                    .OrderByDescending(m => m.EloDelta[bot.Bot])
                    .FirstOrDefault();

                MatchRecord? worstLoss = botPeriodMatches
                    .Where(m => m.EloDelta.TryGetValue(bot.Bot, out double d) && d < 0)
                    .OrderBy(m => m.EloDelta[bot.Bot])
                    .FirstOrDefault();

                double roundedElo = Math.Round(bot.Elo, 2);
                entries.Add(new SnapshotEntry
                {
                    Rank = rank,
                    PrevRank = prevEntry?.Rank,
                    RankDelta = prevEntry is null ? null : prevEntry.Rank - rank,
                    IsNew = prevEntry is null,
                    Bot = bot.Bot,
                    Elo = roundedElo,
                    EloDelta = prevEntry is null ? 0.0 : Math.Round(roundedElo - prevEntry.Elo, 2),
                    Matches = bot.Matches,
                    PeriodMatches = botPeriodMatches.Count,
                    Wins = bot.Wins,
                    PeriodWins = botPeriodMatches.Count(m => m.Winners.Contains(bot.Bot, StringComparer.Ordinal)),
                    Draws = bot.Draws,
                    Losses = bot.Losses,
                    HighlightWinMatchId = bestWin?.MatchId,
                    HighlightWinReplay = bestWin?.ReplayPath,
                    HighlightLossMatchId = worstLoss?.MatchId,
                    HighlightLossReplay = worstLoss?.ReplayPath,
                });
            }

            var snapshot = new LeaderboardSnapshot
            {
                Epoch = nextEpoch,
                CreatedAt = now,
                PeriodStart = prev?.CreatedAt ?? state.LastSnapshotAt,
                PeriodMatchCount = state.MatchesSinceSnapshot,
                TotalMatchCount = state.TotalMatches,
                Mode = config.Mode,
                Map = config.MapSummary(),
                Maps = [.. config.ResolveMaps()],
                Rankings = entries,
            };

            string epochPath = Path.Combine(SnapshotsDir, $"epoch-{nextEpoch:D6}.json");
            string latestPath = Path.Combine(SnapshotsDir, "latest.json");
            string indexPath = Path.Combine(SnapshotsDir, "index.json");

            string json = JsonSerializer.Serialize(snapshot, EloJson.Options);
            File.WriteAllText(epochPath, json, new UTF8Encoding(false));
            File.WriteAllText(latestPath, json, new UTF8Encoding(false));

            var indexItems = Directory.EnumerateFiles(SnapshotsDir, "epoch-*.json")
                .OrderBy(p => p, StringComparer.Ordinal)
                .Select(p =>
                {
                    var snap = JsonSerializer.Deserialize<LeaderboardSnapshot>(File.ReadAllText(p, Encoding.UTF8), EloJson.Options);
                    return new
                    {
                        epoch = snap?.Epoch ?? 0,
                        createdAt = snap?.CreatedAt,
                        periodMatchCount = snap?.PeriodMatchCount ?? 0,
                        totalMatchCount = snap?.TotalMatchCount ?? 0,
                        topBot = snap?.Rankings.FirstOrDefault()?.Bot,
                        topElo = snap?.Rankings.FirstOrDefault()?.Elo,
                        file = Path.GetFileName(p),
                    };
                })
                .ToList();
            File.WriteAllText(indexPath, JsonSerializer.Serialize(indexItems, EloJson.Options), new UTF8Encoding(false));

            state.CurrentEpoch = nextEpoch;
            state.MatchesSinceSnapshot = 0;
            state.LastSnapshotAt = now;
            SaveState(state);
            return snapshot;
        }
    }
}
