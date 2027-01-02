using System.Buffers.Binary;
using System.IO.Compression;
using System.Text.Json;

namespace RaArena;

internal static class FrameSelfTest
{
    internal static async Task RunAsync()
    {
        var folder = Directory.CreateTempSubdirectory("arena-frame-test-");
        List<int> seeks = [];
        int frame = -1;
        try
        {
            var opts = new Options(FrameCommand.Normalize(["--frame", "900", "317", "317", "--cell", "20", "30"]));
            Check(opts.Required("frame") == "900 317 317" && opts.Required("cell") == "20 30", "CLI arguments");
            var index = await FrameCommand.Capture(Send, [900, 317, 317], [20, 30], 1.5, folder.FullName, default);
            Check(seeks.SequenceEqual([317, 900]), "sort and deduplicate frames");
            var data = JsonSerializer.SerializeToElement(index, Program.Json);
            Check(data.GetProperty("frames")[0].GetProperty("frame").GetInt32() == 317, "index schema");
            foreach (var row in index.Frames)
            {
                Check(row.Objects.Count == 4 && row.Objects.Count(o => o.Labelled) == 2, "label collisions");
                Check(row.Objects.All(o => o.Hp == 80 && o.Type == "TEST" && o.Seat == 1), "visible units");
                var path = Path.Combine(folder.FullName, row.File);
                byte[] png = await File.ReadAllBytesAsync(path);
                Check(png[0] == 137 && png[1] == 'P' && png[2] == 'N' && png[3] == 'G', "PNG signature");
                int bytes = BinaryPrimitives.ReadInt32BigEndian(png.AsSpan(33, 4));
                using var compressed = new MemoryStream(png, 41, bytes);
                using var zip = new ZLibStream(compressed, CompressionMode.Decompress);
                byte[] line = new byte[1280 * 3 + 1];
                bool caption = false, label = false;
                for (int y = 0; y < 960; y++)
                {
                    zip.ReadExactly(line);
                    Check(line[0] == 0 && !line.AsSpan(1 + 480 * 3).ContainsAnyExcept((byte)0), "keep sidebar clear");
                    if (y < 32) caption |= line.Contains((byte)255);
                    else label |= line.Contains((byte)0x72);
                }
                Check(caption && label && zip.ReadByte() == -1, "caption and seat color");
            }
            try
            {
                await FrameCommand.Capture(Send, [901], null, 1, folder.FullName, default);
                throw new InvalidOperationException("Accepted frame beyond replay");
            }
            catch (ArgumentException ex) when (ex.Message.Contains("0..900")) { }
        }
        finally { folder.Delete(recursive: true); }

        Task<JsonElement> Send(string cmd, object? fields, CancellationToken token)
        {
            var args = JsonSerializer.SerializeToElement(fields);
            object result = new { };
            switch (cmd)
            {
                case "startup": result = new { last_frame = 900, tick_hz = 45 }; break;
                case "video_meta": result = new { map = "fixture", seats = new[] { new { start = new[] { 10, 20 } } } }; break;
                case "camera":
                    Check(args.GetProperty("cell")[0].GetInt32() == 20 && args.GetProperty("zoom").GetDouble() == 1.5, "camera");
                    break;
                case "seek":
                    frame = args.GetProperty("frame").GetInt32();
                    seeks.Add(frame);
                    result = new { frame, state_hash = "fixture" };
                    break;
                case "render":
                    const int bytes = 1280 * 960 * 4;
                    File.WriteAllBytes(args.GetProperty("path").GetString()!, new byte[bytes]);
                    result = new { frame, width = 1280, height = 960, bytes };
                    break;
                case "video_probe":
                    result = Enumerable.Range(1, 5).Select(id => new[] { id, 10, 20, 80, 1 });
                    break;
                case "video_project":
                    result = new { viewport = new[] { 0, 0, 480, 480 },
                        units = Enumerable.Range(1, 5).Select(id => new { id, visible = id <= 4,
                            type = "TEST", screen = new[] { 250, 200 }, mobile = true }) };
                    break;
                case "view": case "overlay": case "quit": break;
                default: throw new InvalidOperationException(cmd);
            }
            return Task.FromResult(JsonSerializer.SerializeToElement(result));
        }
    }

    private static void Check(bool ok, string message)
    {
        if (!ok) throw new InvalidOperationException($"Frame self-test failed: {message}");
    }
}
