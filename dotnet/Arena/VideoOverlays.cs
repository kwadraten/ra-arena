using System.Text;
using System.Text.Json;

namespace RaArena;

internal sealed record VideoMetadata(string Map, VideoMetadata.Seat[] Seats, int? Winner, string Status)
{
    internal sealed record Seat(string Name, int[]? Start, int? Score);
    internal int[]? Start(int seat) => seat <= Seats.Length ? Seats[seat - 1].Start : null;
    internal string Name(int seat) => seat <= Seats.Length ? Seats[seat - 1].Name : $"P{seat}";
    internal string Match => string.Join("  vs  ", Enumerable.Range(1, Math.Max(2, Seats.Length)).Select(Name));
    internal string Result => Winner is { } w && w >= 1 && w <= Math.Max(2, Seats.Length) ? $"Winner: {Name(w)}" : Status switch
    { "finished" => "Draw", "timeout" => "Time limit", "forfeit" => "Forfeit", _ => "No recorded winner" };
    internal string Score => Seats.Length >= 2 && Seats.All(s => s.Score is not null)
        ? "Final score " + string.Join(" : ", Seats.Select(s => s.Score)) : "";

    internal static VideoMetadata Read(JsonElement doc, Outcome? outcome)
    {
        var seats = doc.GetProperty("seats").EnumerateArray().Select(row =>
            new Seat(row.GetProperty("name").GetString() ?? "Player", row.GetProperty("start").Deserialize<int[]>(),
                row.GetProperty("score").Deserialize<int?>())).ToArray();
        int? winner = outcome is null ? doc.GetProperty("winner").Deserialize<int?>() :
            VideoDirector.SeatOf(outcome.Winner);
        return new(Path.GetFileName(doc.GetProperty("map").GetString() ?? "Unknown map"), seats, winner, outcome?.Status ?? "unknown");
    }
}

internal sealed class VideoOverlays
{
    // Text is data, not ffmpeg arguments or ASS markup. Use safe lookalikes for
    // delimiters, and LF as the only accepted formatting control.
    private static string Literal(string text) => new string(text.Select(c => c switch
    {
        '{' => '｛', '}' => '｝', '\\' => '＼', '\n' => '\n', _ when char.IsControl(c) => ' ', _ => c,
    }).ToArray()).Replace("\n", @"\N");

    internal static string GameTime(long seconds) => $"{seconds / 60:00}:{seconds % 60:00}";
    internal string Script { get; }

    internal VideoOverlays(VideoDirector director, VideoMetadata meta, int hz, int fps, long last, bool automatic = false)
    {
        var script = new StringBuilder("""
            [Script Info]
            ScriptType: v4.00+
            PlayResX: 1280
            PlayResY: 720
            WrapStyle: 0
            ScaledBorderAndShadow: yes

            [V4+ Styles]
            Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
            Style: Card,Arial,50,&H00FFFFFF,&H00FFFFFF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,0,0,5,72,72,0,1
            Style: Info,Arial,25,&H00FFFFFF,&H00FFFFFF,&H300A1017,&H00000000,-1,0,0,0,100,100,0,0,3,7,0,8,26,26,18,1
            Style: Caption,Arial,32,&H00FFFFFF,&H00FFFFFF,&H00090F17,&H00000000,-1,0,0,0,100,100,0,0,1,3,0,2,58,58,34,1

            [Events]
            Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            """).AppendLine();
        int index = 0;
        Card(director.TitleCard, meta.Match, $"{meta.Map}  |  {meta.Result}");
        for (int s = 0; s < director.Segments.Length; s++)
        {
            var segment = director.Segments[s];
            int count = segment.Count(hz, fps);
            if (segment.Info)
            {
                for (int i = 0; i < count;)
                {
                    long seconds = director.Sample(s, i, hz, fps, last, automatic) / hz;
                    int end = i + 1;
                    while (end < count && director.Sample(s, end, hz, fps, last, automatic) / hz == seconds) end++;
                    string score = meta.Score.Length == 0 ? "" : $"  |  {meta.Score}";
                    Event(index + i, index + end, "Info", Literal($"{meta.Match}  |  {GameTime(seconds)}{score}"));
                    i = end;
                }
            }
            if (!string.IsNullOrEmpty(segment.Caption)) Event(index, index + count, "Caption", Literal(segment.Caption));
            index += count;
        }
        Card(director.EndCard, meta.Result, $"Game time {GameTime(last / hz)}" + (meta.Score.Length > 0 ? $"  |  {meta.Score}" : ""));
        Script = script.ToString();

        void Card(VideoCard? card, string title, string subtitle)
        {
            if (card is null) return;
            int end = index + card.Seconds * fps;
            Event(index, end, "Card", @"{\fs21\c&H76CFFF&}RA ARENA\N\N{\fs50\c&HFFFFFF&}" +
                Literal(card.Title ?? title) + @"\N\N{\fs27\b0\c&HE1D5C4&}" + Literal(card.Subtitle ?? subtitle));
            index = end;
        }

        void Event(int start, int end, string style, string text) => script.AppendLine(
            $"Dialogue: 0,{Time(start)},{Time(end)},{style},,0,0,0,,{text}");

        string Time(int frame)
        {
            // Round down to keep the intended first covered frame even when its
            // timestamp lies between two ASS centiseconds (fps <= 60).
            long cs = (long)frame * 100 / fps;
            return $"{cs / 360000}:{cs / 6000 % 60:00}:{cs / 100 % 60:00}.{cs % 100:00}";
        }
    }
}
