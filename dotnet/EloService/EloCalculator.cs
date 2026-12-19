namespace RaArenaElo;

public static class EloCalculator
{
    public sealed record EloUpdateResult(
        Dictionary<string, double> Before,
        Dictionary<string, double> After,
        Dictionary<string, double> Delta);

    /// <summary>
    /// Updates ELO ratings for 1v1 or N-player FFA matches using pairwise comparison
    /// normalized by (N - 1) so rating swings stay comparable across match sizes.
    /// </summary>
    public static EloUpdateResult ApplyMatch(
        EloState state,
        IReadOnlyList<string> participants,
        IReadOnlySet<string> winners,
        IReadOnlyList<int> frames,
        IReadOnlySet<int> forfeitedSeats,
        string status,
        bool ranked,
        double initialElo,
        double kFactor,
        IReadOnlyList<SeatScoreRecord>? endgameScores = null) =>
        ApplyMatchToBots(state.Bots, participants, winners, frames, forfeitedSeats, status, ranked, initialElo, kFactor, endgameScores);

    public static EloUpdateResult ApplyMatchToBots(
        Dictionary<string, BotRating> bots,
        IReadOnlyList<string> participants,
        IReadOnlySet<string> winners,
        IReadOnlyList<int> frames,
        IReadOnlySet<int> forfeitedSeats,
        string status,
        bool ranked,
        double initialElo,
        double kFactor,
        IReadOnlyList<SeatScoreRecord>? endgameScores = null)
    {
        var before = new Dictionary<string, double>(StringComparer.Ordinal);
        var after = new Dictionary<string, double>(StringComparer.Ordinal);
        var delta = new Dictionary<string, double>(StringComparer.Ordinal);

        foreach (string bot in participants.Distinct(StringComparer.Ordinal))
        {
            if (!bots.TryGetValue(bot, out var rating))
            {
                rating = new BotRating { Bot = bot, Elo = initialElo };
                bots[bot] = rating;
            }
            before[bot] = Math.Round(rating.Elo, 2);
            after[bot] = Math.Round(rating.Elo, 2);
            delta[bot] = 0.0;
        }

        if (!ranked || string.Equals(status, "invalid", StringComparison.OrdinalIgnoreCase) || participants.Count < 2)
        {
            foreach (string bot in participants.Distinct(StringComparer.Ordinal))
                bots[bot].Invalid++;
            return new EloUpdateResult(before, after, delta);
        }

        int n = participants.Count;
        var totalScores = endgameScores is { Count: > 0 } ? endgameScores.Select(s => s.TotalScore).ToList() : null;
        int[] tiers = ComputePlacementTiers(participants, winners, frames, forfeitedSeats, totalScores);
        double kNorm = kFactor / Math.Max(1, n - 1);
        var rawDelta = new double[n];

        for (int i = 0; i < n; i++)
        {
            double ri = bots[participants[i]].Elo;
            for (int j = i + 1; j < n; j++)
            {
                if (string.Equals(participants[i], participants[j], StringComparison.Ordinal))
                    continue;
                double rj = bots[participants[j]].Elo;
                double expectedI = 1.0 / (1.0 + Math.Pow(10.0, (rj - ri) / 400.0));
                double actualI = tiers[i] < tiers[j] ? 1.0 : tiers[i] > tiers[j] ? 0.0 : 0.5;
                double shift = kNorm * (actualI - expectedI);
                rawDelta[i] += shift;
                rawDelta[j] -= shift;
            }
        }

        var now = DateTimeOffset.UtcNow;
        bool hasWinner = winners.Count > 0;
        for (int i = 0; i < n; i++)
        {
            string bot = participants[i];
            var rating = bots[bot];
            rating.Elo = Math.Max(100.0, rating.Elo + rawDelta[i]);
            rating.Matches++;
            rating.LastMatchAt = now;
            if (endgameScores is not null && i < endgameScores.Count)
            {
                rating.ScoredMatches++;
                rating.TotalKillScore += endgameScores[i].KillScore;
                rating.TotalSurvivalScore += endgameScores[i].SurvivalScore;
                rating.TotalEndgameScore += endgameScores[i].TotalScore;
            }

            if (!hasWinner)
                rating.Draws++;
            else if (winners.Contains(bot))
                rating.Wins++;
            else
                rating.Losses++;

            after[bot] = Math.Round(rating.Elo, 2);
            delta[bot] = Math.Round(rawDelta[i], 2);
        }

        return new EloUpdateResult(before, after, delta);
    }

    private static int[] ComputePlacementTiers(
        IReadOnlyList<string> participants,
        IReadOnlySet<string> winners,
        IReadOnlyList<int> frames,
        IReadOnlySet<int> forfeitedSeats,
        IReadOnlyList<double>? endgameTotals)
    {
        int n = participants.Count;
        var scores = new (int Index, int Group, int Frames, double TotalScore)[n];
        for (int i = 0; i < n; i++)
        {
            bool isWinner = winners.Contains(participants[i]);
            bool isForfeit = forfeitedSeats.Contains(i);
            int group = isWinner ? 2 : isForfeit ? 0 : 1;
            int f = i < frames.Count ? frames[i] : 0;
            double total = endgameTotals is not null && i < endgameTotals.Count ? endgameTotals[i] : 0.0;
            scores[i] = (i, group, f, total);
        }

        var ordered = scores
            .OrderByDescending(x => x.Group)
            .ThenByDescending(x => x.Frames)
            .ThenByDescending(x => x.TotalScore)
            .ToArray();
        var tiers = new int[n];
        int tier = 0;
        for (int k = 0; k < ordered.Length; k++)
        {
            if (k > 0 && (ordered[k].Group != ordered[k - 1].Group
                          || ordered[k].Frames != ordered[k - 1].Frames
                          || Math.Abs(ordered[k].TotalScore - ordered[k - 1].TotalScore) > 1e-6))
                tier++;
            tiers[ordered[k].Index] = tier;
        }
        return tiers;
    }
}
