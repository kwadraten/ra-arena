using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal sealed record VideoCamera(int[]? Cell = null, ulong? FollowUnit = null, int[]? From = null, int[]? To = null,
    string? Easing = null, double Zoom = 1)
{
    internal static bool IsCell(int[]? cell) => cell is [>= 0 and < 512, >= 0 and < 512];

    internal void Validate(bool locked)
    {
        bool pan = From is not null || To is not null;
        if ((Cell is not null ? 1 : 0) + (FollowUnit is not null ? 1 : 0) + (pan ? 1 : 0) > 1 ||
            Cell is not null && !IsCell(Cell) || pan && (!IsCell(From) || !IsCell(To)) ||
            Easing is not null && (!pan || Easing is not ("linear" or "smoothstep")) ||
            !double.IsFinite(Zoom) || Zoom is < 0.5 or > 4 || FollowUnit == 0)
            throw new ArgumentException("Invalid camera: choose cell, followUnit or from/to; zoom must be 0.5..4");
        if (locked && FollowUnit is not null)
            throw new ArgumentException("Locked videos do not allow followUnit");
    }

    internal object Request(double t) => Cell is not null ? new { cell = Cell, zoom = Zoom } :
        FollowUnit is not null ? new { follow_unit = FollowUnit, zoom = Zoom } :
        From is not null ? new { blend = new { from = From, to = To,
            amount = Easing == "linear" ? t : t * t * (3 - 2 * t) }, zoom = Zoom } :
        new { home = true, zoom = Zoom };
}

internal sealed record VideoSegment([property: JsonRequired] long StartFrame, [property: JsonRequired] long EndFrame, string View = "observer",
    VideoCamera? Camera = null, bool Sidebar = false, bool Info = true, string? Caption = null, int Speed = 1)
{
    internal long FrameCount(int hz, int fps) => ((EndFrame - StartFrame) * fps + hz * Speed - 1) / (hz * Speed);
    internal int Count(int hz, int fps) => checked((int)FrameCount(hz, fps));
    internal long Sample(int index, int hz, int fps) => StartFrame + (long)index * hz * Speed / fps;
}

internal sealed record VideoCard(int Seconds = 3, string? Title = null, string? Subtitle = null);

internal sealed class VideoDirector
{
    public int Version { get; init; } = 1;
    public required VideoSegment[] Segments { get; init; }
    public VideoCard? TitleCard { get; init; }
    public VideoCard? EndCard { get; init; }

    internal static VideoDirector Parse(string json)
    {
        var director = JsonSerializer.Deserialize<VideoDirector>(json, Program.Json)
            ?? throw new ArgumentException("Director must be a JSON object");
        if (director.Segments is { Length: <= 4096 } segments)
            Array.Sort(segments, (left, right) => Nullable.Compare(left?.StartFrame, right?.StartFrame));
        return director;
    }

    internal long Sample(int segment, int index, int hz, int fps, long last, bool automatic)
    {
        var shot = Segments[segment];
        return automatic && segment == Segments.Length - 1 && index == shot.Count(hz, fps) - 1
            ? last : shot.Sample(index, hz, fps);
    }

    /// "p1".."p8" as a 1-based seat.
    internal static int? SeatOf(string? view) =>
        view is ['p', var digit] && digit is >= '1' and <= (char)('0' + MatchPlan.MaxSeats) ? digit - '0' : null;

    internal int Validate(long last, int hz, int fps, int? lockSeat)
    {
        if (Version != 1 || Segments is not { Length: >= 1 and <= 4096 })
            throw new ArgumentException("Director version 1 needs 1..4096 segments");
        long end = 0, count = 0;
        foreach (var segment in Segments)
        {
            if (segment is null || segment.StartFrame < end || segment.EndFrame <= segment.StartFrame ||
                segment.EndFrame - 1 > last || segment.Speed is not (1 or 2 or 4) ||
                segment.View is not ("observer" or "own") && SeatOf(segment.View) is null)
                throw new ArgumentException("Segments must have ordered, non-overlapping replay ranges, view observer/p1..p8/own and speed 1/2/4");
            if (lockSeat is { } seat && segment.View != "own" && segment.View != $"p{seat}")
                throw new ArgumentException($"Locked video segment must use own or p{seat}");
            if (lockSeat is null && segment.View == "own")
                throw new ArgumentException("view own requires a locked seat");
            segment.Camera?.Validate(lockSeat is not null);
            Text(segment.Caption);
            end = segment.EndFrame;
            count += segment.FrameCount(hz, fps);
        }
        foreach (var card in new[] { TitleCard, EndCard })
        {
            if (card is null) continue;
            if (card.Seconds is < 1 or > 15) throw new ArgumentException("Card seconds must be 1..15");
            Text(card.Title);
            Text(card.Subtitle);
            count += card.Seconds * fps;
        }
        if (count > 7200 * fps) throw new ArgumentException("Video exceeds two hours");
        return (int)count;

        static void Text(string? text)
        {
            if (text is { Length: > 160 } || text?.Any(c => char.IsControl(c) && c != '\n') == true)
                throw new ArgumentException("Card/caption text is limited to 160 characters and LF line breaks");
        }
    }

    internal static VideoDirector Auto(long last, int hz, int? lockSeat)
    {
        long available = last + 1;
        // Reserve 6s for cards. Full-length reels sample 4 portions of the replay,
        // using 2x where there is room; short replays simply play through.
        int speed = available >= 108L * hz ? 2 : 1;
        string view = lockSeat is null ? "observer" : "own";
        VideoSegment[] segments;
        if (available <= 54L * hz)
            segments = [new(0, available, view)];
        else
        {
            var cuts = new List<VideoSegment>();
            var lengths = new[] { 10, 14, 14, 16 };
            long gapFrames = available - 54L * hz * speed;
            long end = 0;
            for (int i = 0; i < lengths.Length; i++)
            {
                long start = end + (i == 0 ? 0 : gapFrames * i / 3 - gapFrames * (i - 1) / 3);
                end = start + lengths[i] * (long)hz * speed;
                cuts.Add(new(start, end, view, Speed: speed));
            }
            segments = cuts.ToArray();
        }
        return new() { Segments = segments, TitleCard = new(), EndCard = new() };
    }
}

internal readonly record struct VideoUnit(ulong Id, int X, int Y, int Hp);

internal static class AutoCamera
{
    internal static int[]? Hotspot(VideoUnit[] before, VideoUnit[] now)
    {
        var current = now.ToDictionary(u => u.Id);
        var buckets = new Dictionary<(int X, int Y), (long Weight, long X, long Y)>();
        foreach (var unit in before)
        {
            bool present = current.TryGetValue(unit.Id, out var next);
            long weight = present ? Math.Min(120L, (long)unit.Hp - next.Hp) : 160;
            if (weight <= 0) continue;
            var spot = present ? next : unit;
            var key = (spot.X / 12, spot.Y / 12);
            var old = buckets.GetValueOrDefault(key);
            buckets[key] = (old.Weight + weight, old.X + spot.X * weight, old.Y + spot.Y * weight);
        }
        if (buckets.Count == 0) return null;
        var best = buckets.OrderByDescending(p => p.Value.Weight).ThenBy(p => p.Key).First().Value;
        return [(int)(best.X / best.Weight), (int)(best.Y / best.Weight)];
    }
}
