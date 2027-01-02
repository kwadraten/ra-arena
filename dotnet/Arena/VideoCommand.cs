using System.Diagnostics;
using System.Globalization;
using System.IO.Pipes;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace RaArena;

internal sealed record VideoOptions(int Width, int Height, int Fps, int Crf, string? Viewer, string Ffmpeg, bool Hash)
{
    public string Resolution => $"{Width}x{Height}";

    public static VideoOptions Parse(Options opts, string? viewer = null, bool standalone = true)
    {
        var dimensions = (opts.Optional("resolution") ?? "1280x720").Split('x', 'X');
        if (dimensions.Length != 2 || !int.TryParse(dimensions[0], out int w) || !int.TryParse(dimensions[1], out int h) ||
            w is < 320 or > 4096 || h is < 240 or > 4096 || (w | h) % 2 != 0)
            throw new ArgumentException("--resolution needs even dimensions (320x240 to 4096x4096)");
        if ((opts.Optional("audio") ?? "none") != "none")
            throw new ArgumentException("Only --audio none is supported; SFX export is not implemented");
        return new(w, h, Number("fps", 30, 1, 60), Number("crf", 20, 0, 51),
            standalone ? opts.Optional("viewer") : viewer, opts.Optional("ffmpeg") ?? "ffmpeg", opts.Flag("raw-hash"));

        int Number(string option, int fallback, int min, int max) => opts.Optional(option) is not { } raw ? fallback :
            int.TryParse(raw, out int n) && n >= min && n <= max ? n :
                throw new ArgumentException($"--{option} must be {min}..{max}");
    }
}

internal sealed record RoundVideo(string Mode, string View, string? Bot, VideoOptions Encoding)
{
    internal static string? ResolveBot(string? requested, Dictionary<string, PreparedBot> scripts)
    {
        if (requested is not null) return requested;
        string[] owners = scripts.Where(p => !p.Value.Spec.Redact).Select(p => p.Key).Take(2).ToArray();
        return owners.Length == 1 ? owners[0] : null;
    }

    public static RoundVideo? Parse(Options opts, string? viewer)
    {
        string mode = opts.Optional("video") ?? "none";
        if (mode == "none") return null;
        string view = opts.Optional("video-view") ?? "observer";
        string? bot = opts.Optional("video-bot");
        if (view is not ("observer" or "own") || bot is not null && view != "own")
            throw new ArgumentException("--video-view must be observer or own; --video-bot requires own");
        return new(mode == "auto" ? mode : Path.GetFullPath(mode), view, bot, VideoOptions.Parse(opts, viewer, false));
    }
}

internal static class VideoCommand
{
    private static readonly TimeSpan CommandTimeout = TimeSpan.FromMinutes(3);

    internal static async Task RunAsync(Options opts, CancellationToken ct)
    {
        string replay = opts.Required("replay"), output = opts.Required("out");
        string? director = opts.Optional("director"), game = opts.Optional("game");
        bool auto = opts.Flag("auto");
        if (auto == (director is not null)) throw new ArgumentException("Specify either --director FILE or --auto");
        int? locked = opts.Optional("lock-seat") switch
        {
            null => null,
            var raw when int.TryParse(raw, NumberStyles.None, CultureInfo.InvariantCulture, out int n) && n is >= 1 and <= MatchPlan.MaxSeats => n,
            _ => throw new ArgumentException($"--lock-seat must be 1..{MatchPlan.MaxSeats}"),
        };
        var encoding = VideoOptions.Parse(opts);
        opts.CheckUnused();
        await RenderAsync(replay, director, output, encoding, game, locked, null, ct);
    }

    internal static async Task RenderAsync(string replay, string? script, string output, VideoOptions opt, string? game,
        int? locked, Outcome? outcome, CancellationToken ct)
    {
        string root = RunOptions.ProjectRoot();
        string retail = GameDir.Resolve(game, root, ra2: null);
        replay = Path.GetFullPath(replay);
        output = Path.GetFullPath(output);
        if (!File.Exists(replay)) throw new FileNotFoundException($"Completed VERA replay not found: {replay}");
        if (!Path.GetExtension(output).Equals(".mp4", StringComparison.OrdinalIgnoreCase) || File.Exists(output) ||
            Directory.Exists(output) || Assets.IsWithin(retail, output))
            throw new ArgumentException("--out must be a new .mp4 file outside the retail game directory");
        VideoDirector? director = script is null ? null : VideoDirector.Parse(await File.ReadAllTextAsync(script, ct));
        string viewer = ResolveViewer(root, opt.Viewer);
        var clock = Stopwatch.StartNew();
        // Encode beside the destination, so publishing is atomic even when temp lives on a different volume.
        Directory.CreateDirectory(Path.GetDirectoryName(output)!);
        string scratch = Directory.CreateTempSubdirectory("ra-arena-video-").FullName;
        string partial = Path.Combine(Path.GetDirectoryName(output)!, $".arena-{Guid.NewGuid():N}.mp4");
        try
        {
            await EncodeAsync();
            File.Move(partial, output);
            Console.WriteLine($"Video: {output}");
        }
        finally
        {
            try { File.Delete(partial); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
            try { Directory.Delete(scratch, recursive: true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }

        async Task EncodeAsync()
        {
            using var control = new ViewerSession(viewer, root, replay, retail, opt.Resolution, locked);
            var Send = control.Send;
            var opened = await Send("startup", null, ct);
            long last = opened.GetProperty("last_frame").GetInt64();
            int hz = opened.GetProperty("tick_hz").GetInt32();
            if (last is < 0 or > int.MaxValue || hz is < 1 or > 1000)
                throw new InvalidDataException("Unsupported replay clock");
            var meta = VideoMetadata.Read(await Send("video_meta", null, ct), outcome);
            if (locked is { } lockedSeat && meta.Start(lockedSeat) is null)
                throw new InvalidDataException("Viewer did not bind the requested locked seat");
            director ??= VideoDirector.Auto(last, hz, locked);
            int count = director.Validate(last, hz, opt.Fps, locked);
            var subtitles = new VideoOverlays(director, meta, hz, opt.Fps, last, automatic: script is null);
            const string overlay = "overlay.ass";
            await File.WriteAllTextAsync(Path.Combine(scratch, overlay), subtitles.Script, new UTF8Encoding(false), ct);
            string ffmpeg = Path.IsPathRooted(opt.Ffmpeg) || opt.Ffmpeg.Contains('/') || opt.Ffmpeg.Contains('\\')
                ? Path.GetFullPath(opt.Ffmpeg) : opt.Ffmpeg;
            using var encoder = new VideoChild(ffmpeg, scratch,
                ["-hide_banner", "-loglevel", "error", "-n", "-f", "rawvideo", "-pixel_format", "bgra", "-video_size", opt.Resolution,
                 "-framerate", opt.Fps.ToString(), "-i", "pipe:0", "-vf", $"ass={overlay}", "-an", "-c:v", "libx264",
                 "-preset", "veryfast", "-crf", opt.Crf.ToString(), "-pix_fmt", "yuv420p", "-movflags", "+faststart", partial], reply: false);
            using var hash = opt.Hash ? IncrementalHash.CreateHash(HashAlgorithmName.SHA256) : null;
            var pixels = new byte[checked(opt.Width * opt.Height * 4)];
            string pipeName = $"ra-arena-video-{Guid.NewGuid():N}";
            using var pipe = OperatingSystem.IsWindows() ? new NamedPipeServerStream(pipeName, PipeDirection.In, 1,
                PipeTransmissionMode.Byte, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly, 256 * 1024, 0) : null;
            string framePath = pipe is not null ? $@"\\.\pipe\{pipeName}" : Path.Combine(scratch, "frame.bgra");
            long frame = opened.GetProperty("frame").GetInt64();
            double advanceMs = 0, renderMs = 0, widestStepMs = 0;
            long widestStep = 0;
            int rendered = 0;
            string? currentView = null;

            await Card(director.TitleCard);
            for (int s = 0; s < director.Segments.Length; s++)
            {
                var segment = director.Segments[s];
                if (locked is null && currentView != segment.View)
                {
                    object player = segment.View == "observer" ? "observer" : VideoDirector.SeatOf(segment.View)!.Value;
                    await Send("view", new { player }, ct);
                    currentView = segment.View;
                }
                await Send("overlay", new { sidebar = segment.Sidebar, info = false }, ct);
                await Advance(segment.StartFrame);
                var camera = segment.Camera ?? new VideoCamera();
                bool action = script is null && locked is null && meta.Start(1) is not null;
                if (script is null)
                    camera = new(Cell: meta.Start(locked ?? (s == 1 ? 2 : 1)), Zoom: 0.85);
                await Send("camera", camera.Request(0), ct);
                VideoUnit[] previous = action ? await Probe() : [];
                int frames = segment.Count(hz, opt.Fps);
                for (int i = 0; i < frames; i++)
                {
                    await Advance(director.Sample(s, i, hz, opt.Fps, last, automatic: script is null));
                    if (i > 0 && camera.From is not null)
                        await Send("camera", camera.Request((double)i / (frames - 1)), ct);
                    if (action && i > 0 && i % opt.Fps == 0)
                    {
                        var next = await Probe();
                        if ((s > 0 || i >= 10 * opt.Fps) && AutoCamera.Hotspot(previous, next) is { } spot && VideoCamera.IsCell(spot))
                            await Send("camera", new VideoCamera(Cell: spot, Zoom: 0.85).Request(0), ct);
                        previous = next;
                    }
                    await Capture();
                    await WriteFrame();
                }
            }
            await Advance(last); // verifies skipped tail and any terminal service step, even for a short reel
            await Card(director.EndCard);
            await Send("quit", null, ct);
            encoder.Process.StandardInput.Close();
            await encoder.CheckExitAsync(ct);
            await control.CheckExitAsync(ct);
            Console.WriteLine($"{count} frames at {opt.Fps} fps; {clock.Elapsed.TotalSeconds:F2}s wall, " +
                $"{advanceMs / 1000:F2}s stepping (largest step {widestStep} frames in {widestStepMs:F0}ms), " +
                $"{rendered / Math.Max(0.001, renderMs / 1000):F1} capture fps " +
                "(viewer render/readback and frame transfer, excludes stepping & encode)");
            if (hash is not null) Console.WriteLine($"Raw BGRA SHA-256: {Convert.ToHexString(hash.GetHashAndReset()).ToLowerInvariant()}");

            async Task Advance(long target)
            {
                long delta = target - frame;
                if (delta == 0) return;
                if (delta < 0) throw new InvalidDataException("Director tried to step backwards");
                var reply = await Send("step", new { frames = delta }, ct);
                frame = reply.GetProperty("frame").GetInt64();
                if (frame != target) throw new InvalidDataException("Viewer landed on the wrong replay frame");
                double ms = reply.GetProperty("elapsed_ms").GetDouble();
                advanceMs += ms;
                if (delta > widestStep) { widestStep = delta; widestStepMs = ms; }
            }

            async Task<VideoUnit[]> Probe() => (await Send("video_probe", null, ct)).EnumerateArray()
                .Select(row => new VideoUnit(row[0].GetUInt64(), row[1].GetInt32(), row[2].GetInt32(), row[3].GetInt32())).ToArray();

            async Task Capture()
            {
                var start = Stopwatch.GetTimestamp();
                using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
                limit.CancelAfter(CommandTimeout);
                Task? read = pipe is null ? null : ReadPipe(pipe, limit.Token);
                try
                {
                    var reply = await Send("render", new { format = "raw", path = framePath, hash = false }, limit.Token);
                    if (reply.GetProperty("frame").GetInt64() != frame || reply.GetProperty("bytes").GetInt32() != pixels.Length ||
                        reply.GetProperty("width").GetInt32() != opt.Width || reply.GetProperty("height").GetInt32() != opt.Height)
                        throw new InvalidDataException("Viewer returned invalid raw frame dimensions or frame number");
                    if (read is not null) await read;
                    else
                    {
                        await using (var file = File.OpenRead(framePath)) await file.ReadExactlyAsync(pixels, limit.Token);
                        File.Delete(framePath);
                    }
                }
                catch (OperationCanceledException) when (!ct.IsCancellationRequested)
                { throw new IOException("Viewer raw capture timed out"); }
                finally
                {
                    if (read is not null)
                    {
                        limit.Cancel();
                        // On command failure, stop an outstanding accept/read before disposing the pipe.
                        try { await read; } catch (Exception e) when (e is OperationCanceledException or IOException) { }
                        if (pipe!.IsConnected) pipe.Disconnect();
                    }
                }
                renderMs += Stopwatch.GetElapsedTime(start).TotalMilliseconds;
                rendered++;
            }

            async Task ReadPipe(NamedPipeServerStream server, CancellationToken token)
            {
                await server.WaitForConnectionAsync(token);
                await server.ReadExactlyAsync(pixels, token);
            }

            async Task Card(VideoCard? card)
            {
                if (card is null) return;
                Array.Clear(pixels);
                for (int i = 0; i < card.Seconds * opt.Fps; i++) await WriteFrame();
            }

            async Task WriteFrame()
            {
                try { await encoder.Process.StandardInput.BaseStream.WriteAsync(pixels, ct).AsTask().WaitAsync(CommandTimeout, ct); }
                catch (TimeoutException) { throw new IOException("ffmpeg stopped accepting frames"); }
                catch (IOException e) { throw new IOException($"ffmpeg could not accept a frame: {await encoder.DiagnosticAsync()}", e); }
                hash?.AppendData(pixels);
            }
        }
    }

    internal static string ResolveViewer(string root, string? supplied)
    {
        string executable = "ra-arena-viewer" + (OperatingSystem.IsWindows() ? ".exe" : "");
        string viewer = supplied is { } path ? Path.GetFullPath(path) : new[] {
            Path.Combine(root, "target", "fast", executable),
            Path.Combine(root, "third_party", "vera20k", "target", "fast", executable),
        }.FirstOrDefault(File.Exists) ?? Path.Combine(root, "target", "fast", executable);
        if (!File.Exists(viewer)) throw new FileNotFoundException($"Viewer not found: {viewer}; see docs/vera-viewer.md");
        return viewer;
    }

    internal sealed class ViewerSession : IDisposable
    {
        private readonly VideoChild control;
        private int id;

        internal ViewerSession(string viewer, string root, string replay, string retail,
            string resolution, int? locked = null)
        {
            var args = new List<string> { "--arena-control", "stdin", "--arena-replay", replay, "--offscreen", "--resolution", resolution, "--ra2-dir", retail };
            if (locked is { } seat) args.AddRange(["--lock-view", seat.ToString()]);
            control = new VideoChild(viewer, root, args, reply: true);
        }

        internal Task CheckExitAsync(CancellationToken ct) => control.CheckExitAsync(ct);
        public void Dispose() => control.Dispose();

        internal async Task<JsonElement> Send(string command, object? fields, CancellationToken token)
        {
            // --arena-replay selects the edition before loading assets and replies with a null id.
            bool startup = command == "startup";
            var request = new Dictionary<string, object?> { ["id"] = startup ? null : ++id, ["cmd"] = command };
            if (fields is not null)
                foreach (var field in JsonSerializer.SerializeToElement(fields).EnumerateObject()) request[field.Name] = field.Value;
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(token);
            timeout.CancelAfter(CommandTimeout);
            try
            {
                if (!startup)
                {
                    await control.Process.StandardInput.WriteLineAsync(JsonSerializer.Serialize(request).AsMemory(), timeout.Token);
                    await control.Process.StandardInput.FlushAsync(timeout.Token);
                }
                string line = await control.Process.StandardOutput.ReadLineAsync(timeout.Token)
                    ?? throw new IOException($"Viewer exited during {command}: {await control.DiagnosticAsync()}");
                using var doc = JsonDocument.Parse(line);
                var responseId = doc.RootElement.GetProperty("id");
                bool ok = doc.RootElement.GetProperty("ok").GetBoolean();
                if (!ok && (responseId.ValueKind == JsonValueKind.Null || responseId.GetInt32() == id))
                    throw new InvalidDataException($"Viewer {command}: {doc.RootElement.GetProperty("error").GetProperty("message").GetString()}");
                if (startup ? responseId.ValueKind != JsonValueKind.Null
                    : responseId.ValueKind != JsonValueKind.Number || responseId.GetInt32() != id)
                    throw new InvalidDataException("Viewer reply ID mismatch");
                return doc.RootElement.GetProperty("result").Clone();
            }
            catch (OperationCanceledException) when (!token.IsCancellationRequested)
            { throw new IOException($"Viewer {command} timed out"); }
        }
    }


    private sealed class VideoChild : IDisposable
    {
        internal Process Process { get; }
        private readonly Task<string> _stderr;
        private readonly string _name;

        internal VideoChild(string file, string cwd, IEnumerable<string> args, bool reply)
        {
            _name = Path.GetFileName(file);
            var info = new ProcessStartInfo(file) { UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = cwd,
                RedirectStandardInput = true, RedirectStandardOutput = reply, RedirectStandardError = true,
                StandardInputEncoding = new UTF8Encoding(false), StandardOutputEncoding = reply ? Encoding.UTF8 : null };
            foreach (var arg in args) info.ArgumentList.Add(arg);
            Process = Process.Start(info) ?? throw new IOException($"Could not start {_name}");
            _stderr = DrainAsync(Process.StandardError);
        }

        internal async Task<string> DiagnosticAsync()
        {
            try { return await _stderr.WaitAsync(TimeSpan.FromSeconds(2)); }
            catch (TimeoutException) { return "no diagnostic available"; }
        }

        internal async Task CheckExitAsync(CancellationToken ct)
        {
            try { await Process.WaitForExitAsync(ct).WaitAsync(CommandTimeout, ct); }
            catch (TimeoutException) { throw new IOException($"{_name} did not exit"); }
            if (Process.ExitCode != 0) throw new IOException($"{_name} exited {Process.ExitCode}: {await DiagnosticAsync()}");
        }

        private static async Task<string> DrainAsync(StreamReader reader)
        {
            var tail = new StringBuilder();
            var buffer = new char[2048];
            try
            {
                int n;
                while ((n = await reader.ReadAsync(buffer)) != 0)
                {
                    tail.Append(buffer, 0, n);
                    if (tail.Length > 8192) tail.Remove(0, tail.Length - 8192);
                }
            }
            catch (Exception e) when (e is IOException or ObjectDisposedException) { }
            return tail.ToString().Trim();
        }

        public void Dispose()
        {
            try { if (!Process.HasExited) { Process.Kill(entireProcessTree: true); Process.WaitForExit(3000); } }
            catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
            finally { Process.Dispose(); }
        }
    }
}
