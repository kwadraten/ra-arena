using System.Text.Json;

namespace RaArena;

internal static class VideoSelfTest
{
    internal static void Run()
    {
        var script = VideoDirector.Parse("""
            {"version":1,"titleCard":{"seconds":2},"segments":[
                {"startFrame":120,"endFrame":151,"view":"p2","camera":{"followUnit":4294967297},"speed":2},
                {"startFrame":0,"endFrame":15,"view":"p1","camera":{"from":[10,10],"to":[20,21]}}
            ]}
            """);
        Require(script.Validate(150, 45, 30, null) == 81 && script.Segments[0].Sample(3, 45, 30) == 4 &&
            script.Segments[1].Sample(10, 45, 30) == 150, "frame ordering, half-open ranges, inclusive last replay frame, and 2x sampling");
        var pan = JsonSerializer.SerializeToElement(script.Segments[0].Camera!.Request(0.25));
        Require(pan.GetProperty("blend").GetProperty("amount").GetDouble() == 0.15625, "smoothstep easing");
        Reject(() => script.Validate(149, 45, 30, null));
        Reject(() => script.Validate(150, 45, 30, 1));
        Reject(() => VideoDirector.Parse("""{"segments":[{"startFrame":0,"endFrame":50},{"startFrame":40,"endFrame":70}]}""").Validate(90, 45, 30, null));
        Reject(() => VideoDirector.Parse("""{"segments":[{"startFrame":0,"endFrame":10,"camera":{"cell":[1,2],"followUnit":2}}]}""").Validate(10, 45, 30, null));
        Reject(() => VideoDirector.Parse("""{"segments":[{"startFrame":0,"endFrame":10,"view":"own","camera":{"followUnit":2}}]}""").Validate(10, 45, 30, 2));
        Reject(() => VideoDirector.Parse("""{"segments":[{"startFrame":0,"endFrame":10,"speed":3}]}""").Validate(10, 45, 30, null));
        Reject(() => VideoDirector.Parse("""{"segments":[{"endFrame":10}]}"""));
        Reject(() => VideoDirector.Parse("""{"segments":[{"startFrame":0,"endFrame":10,"zoom":2}]}"""));

        foreach (int last in new[] { 2430, 4000, 4860, 27000 })
        {
            var auto = VideoDirector.Auto(last, 45, null);
            Require(auto.Validate(last, 45, 30, null) == 1800 && auto.Segments[0].StartFrame == 0 &&
                auto.Segments[^1].EndFrame == last + 1 && auto.Segments.All(s => s.View == "observer"), "60s auto reel spans opening and finale");
            Require(auto.Sample(3, auto.Segments[3].Count(45, 30) - 1, 45, 30, last, true) == last, "auto shows final tick");
        }
        Require(VideoDirector.Auto(89, 45, 2).Validate(89, 45, 30, 2) == 240, "short locked replay is not padded");
        VideoUnit[] before = [new(1, 10, 10, 200), new(2, 28, 28, 400), new(3, 30, 32, 100)];
        VideoUnit[] after = [new(1, 10, 10, 210), new(2, 32, 28, 280)];
        Require(AutoCamera.Hotspot(before, after) is { } cell && cell.SequenceEqual([30, 30]), "damage and disappearing units locate a hotspot");
        Require(AutoCamera.Hotspot(before, before) is null, "idle frame keeps its camera");
        Require(AutoCamera.Hotspot([new(2, 20, 20, 1), new(1, 1, 1, 1)], []) is [1, 1], "deterministic tie breaker");
        var overlay = new VideoOverlays(script, new("arena.map", [new("P1{\\p1}", [1, 2], 15), new("B", [3, 4], 60)], 2, "finished"), 45, 30, 150).Script;
        Require(overlay.Contains("P1｛＼p1｝") && overlay.Contains("Winner: B") && overlay.Contains("Final score 15 : 60"), "overlay metadata and escaping");
    }

    private static void Reject(Action action)
    {
        try { action(); }
        catch (Exception e) when (e is ArgumentException or JsonException) { return; }
        throw new InvalidOperationException("Video self-test failed: expected invalid director");
    }

    private static void Require(bool ok, string message)
    {
        if (!ok) throw new InvalidOperationException($"Video self-test failed: {message}");
    }
}
