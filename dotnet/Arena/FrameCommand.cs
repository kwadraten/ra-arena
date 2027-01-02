using System.Globalization;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal static class FrameCommand
{
    private const int Width = 1280, Height = 960;

    // Keep the original --frame N ... and --cell X Y spelling with the shared options parser.
    internal static string[] Normalize(string[] args)
    {
        List<string> result = [];
        for (int i = 0; i < args.Length;)
        {
            string key = args[i++];
            result.Add(key);
            if (key is not ("--frame" or "--cell")) continue;
            int start = i;
            while (i < args.Length && !args[i].StartsWith("--", StringComparison.Ordinal)) ++i;
            if (start == i || (key == "--cell" && i - start != 2))
                throw new ArgumentException($"Expected {(key == "--frame" ? "frame numbers" : "X Y")} after {key}");
            result.Add(string.Join(' ', args[start..i]));
        }
        return result.ToArray();
    }

    internal static async Task RunAsync(Options opts, CancellationToken ct)
    {
        string replay = Path.GetFullPath(opts.Required("replay"));
        string output = Path.TrimEndingDirectorySeparator(Path.GetFullPath(opts.Required("out")));
        int[] frames = Numbers(opts.Required("frame"));
        int[]? cell = opts.Optional("cell") is { } coords ? Numbers(coords) : null;
        if (!double.TryParse(opts.Optional("zoom") ?? "1", NumberStyles.Float, CultureInfo.InvariantCulture, out double zoom)
            || !double.IsFinite(zoom) || zoom is < 0.5 or > 4)
            throw new ArgumentException("--zoom must be 0.5 to 4");
        string root = Directory.GetCurrentDirectory();
        string retail = GameDir.Resolve(opts.Optional("game"), root, ra2: null);
        string viewer = VideoCommand.ResolveViewer(root, opts.Optional("viewer"));
        opts.CheckUnused();
        if (!File.Exists(replay)) throw new FileNotFoundException($"Missing replay: {replay}");
        if (Path.Exists(output) || Assets.IsWithin(retail, output))
            throw new ArgumentException("--out must be a new directory outside the game installation");
        string parent = Directory.CreateDirectory(Path.GetDirectoryName(output)!).FullName;
        string scratch = Directory.CreateDirectory(Path.Combine(parent, $".arena-frames-{Guid.NewGuid():N}")).FullName;
        try
        {
            using var session = new VideoCommand.ViewerSession(viewer, root, replay, retail, $"{Width}x{Height}");
            var index = await Capture(session.Send, frames, cell, zoom, scratch, ct);
            await session.CheckExitAsync(ct);
            await File.WriteAllTextAsync(Path.Combine(scratch, "index.json"),
                JsonSerializer.Serialize(index, new JsonSerializerOptions(Program.Json) { WriteIndented = true }), ct);
            Directory.Move(scratch, output);
            foreach (var row in index.Frames) Console.WriteLine(Path.Combine(output, row.File));
        }
        finally
        {
            if (Directory.Exists(scratch)) Directory.Delete(scratch, recursive: true);
        }

        static int[] Numbers(string text) => text.Split(' ').Select(value =>
            int.TryParse(value, NumberStyles.Integer, CultureInfo.InvariantCulture, out var n)
                ? n : throw new ArgumentException($"Expected an integer, got '{value}'")).ToArray();
    }

    internal record Index(string Map, int Hz, int[] Cell, double Zoom, List<Frame> Frames);
    internal record Frame([property: JsonPropertyName("frame")] int Number, string File, string StateHash, List<VisibleObject> Objects);
    internal record VisibleObject(int Seat, string Type, int Hp, int[] Cell, double[] Screen, bool Mobile)
    {
        public bool Labelled { get; set; }
    }

    internal static async Task<Index> Capture(Func<string, object?, CancellationToken, Task<JsonElement>> send,
        int[] requested, int[]? cell, double zoom, string directory, CancellationToken ct)
    {
        var opened = await send("startup", null, ct);
        long last = opened.GetProperty("last_frame").GetInt64();
        int hz = opened.GetProperty("tick_hz").GetInt32();
        if (hz <= 0) throw new InvalidDataException("Invalid replay clock");
        if (requested.Length == 0 || requested.Any(n => n < 0 || n > last))
            throw new ArgumentException($"Frame must be in 0..{last}");
        var meta = await send("video_meta", null, ct);
        var seats = meta.GetProperty("seats");
        if (cell is null && seats.GetArrayLength() > 0 && seats[0].TryGetProperty("start", out var start))
            cell = start.Deserialize<int[]>();
        if (cell is not { Length: 2 }) throw new ArgumentException("No P1 start in replay, specify --cell X Y");
        await send("view", new { player = "observer" }, ct);
        await send("overlay", new { sidebar = true, info = true }, ct);
        await send("camera", new { cell, zoom }, ct);
        Index index = new(meta.GetProperty("map").GetString()!, hz, cell, zoom, []);
        string raw = Path.Combine(directory, "frame.bgra");
        byte[] pixels = new byte[Width * Height * 4];
        foreach (int frame in requested.Distinct().Order())
        {
            var status = await send("seek", new { frame }, ct);
            if (status.GetProperty("frame").GetInt64() != frame)
                throw new InvalidDataException("Unexpected replay frame");
            var render = await send("render", new { format = "raw", path = raw, hash = false }, ct);
            if (render.GetProperty("frame").GetInt64() != frame || render.GetProperty("bytes").GetInt32() != pixels.Length
                || render.GetProperty("width").GetInt32() != Width || render.GetProperty("height").GetInt32() != Height)
                throw new InvalidDataException("Unexpected rendered frame or dimensions");
            await using (var file = File.OpenRead(raw))
            {
                if (file.Length != pixels.Length) throw new InvalidDataException("Invalid raw frame size");
                await file.ReadExactlyAsync(pixels, ct);
            }
            File.Delete(raw);

            var rows = (await send("video_probe", null, ct)).EnumerateArray().ToDictionary(r => r[0].GetUInt64());
            List<VisibleObject> objects = [];
            var canvas = new FrameCanvas(pixels, Width, Height);
            int seconds = frame / hz;
            canvas.Caption(FormattableString.Invariant($"F {frame}    {seconds / 60:00}:{seconds % 60:00}    Cell {cell[0]},{cell[1]}    {zoom:G}x"));
            double[]? viewport = null;
            // Limit request size even for 64-bit identifiers and large armies.
            foreach (var units in rows.Keys.Chunk(1024))
            {
                var projection = await send("video_project", new { units }, ct);
                viewport ??= projection.GetProperty("viewport").Deserialize<double[]>();
                if (viewport is not { Length: 4 }) throw new InvalidDataException("Invalid tactical viewport");
                foreach (var obj in projection.GetProperty("units").EnumerateArray())
                {
                    if (!obj.GetProperty("visible").GetBoolean()) continue;
                    var row = rows[obj.GetProperty("id").GetUInt64()];
                    bool mobile = obj.GetProperty("mobile").GetBoolean();
                    string? type = obj.TryGetProperty("type", out var code) ? code.GetString() : null;
                    objects.Add(new(row[4].GetInt32(), string.IsNullOrEmpty(type) ? (mobile ? "Unit" : "Building") : type,
                        row[3].GetInt32(), [row[1].GetInt32(), row[2].GetInt32()],
                        obj.GetProperty("screen").Deserialize<double[]>()!, mobile));
                }
            }
            foreach (var obj in objects.OrderBy(o => o.Mobile)) obj.Labelled = canvas.Label(obj, viewport!);
            string name = $"frame-{frame:D8}.png";
            canvas.Save(Path.Combine(directory, name));
            index.Frames.Add(new(frame, name, status.GetProperty("state_hash").GetString()!, objects));
        }
        await send("quit", null, ct);
        return index;
    }
}
