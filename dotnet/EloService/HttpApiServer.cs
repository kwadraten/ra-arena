using System.Net;
using System.Text;
using System.Text.Json;

namespace RaArenaElo;

public sealed class HttpApiServer : IDisposable
{
    private readonly HttpListener _listener = new();
    private readonly EloStorage _storage;
    private readonly Func<EloState> _stateAccessor;
    private CancellationTokenSource? _cts;
    private Task? _loopTask;

    public HttpApiServer(string prefix, EloStorage storage, Func<EloState> stateAccessor)
    {
        _listener.Prefixes.Add(prefix.EndsWith('/') ? prefix : prefix + "/");
        _storage = storage;
        _stateAccessor = stateAccessor;
    }

    public void Start()
    {
        _listener.Start();
        _cts = new CancellationTokenSource();
        _loopTask = Task.Run(() => ServeLoopAsync(_cts.Token));
    }

    private async Task ServeLoopAsync(CancellationToken ct)
    {
        while (!ct.IsCancellationRequested && _listener.IsListening)
        {
            HttpListenerContext ctx;
            try
            {
                ctx = await _listener.GetContextAsync().WaitAsync(ct);
            }
            catch (OperationCanceledException)
            {
                break;
            }
            catch (HttpListenerException)
            {
                break;
            }

            _ = Task.Run(() => HandleContext(ctx), ct);
        }
    }

    private void HandleContext(HttpListenerContext ctx)
    {
        try
        {
            string path = ctx.Request.Url?.AbsolutePath.TrimEnd('/') ?? "";
            if (path == "/api/health")
            {
                var st = _stateAccessor();
                WriteJson(ctx.Response, 200, new
                {
                    status = "ok",
                    epoch = st.CurrentEpoch,
                    totalMatches = st.TotalMatches,
                    matchesSinceSnapshot = st.MatchesSinceSnapshot,
                    lastSnapshotAt = st.LastSnapshotAt,
                });
                return;
            }

            if (path == "/api/standings/latest")
            {
                var snap = _storage.LoadLatestSnapshot();
                if (snap is null)
                {
                    WriteJson(ctx.Response, 404, new { error = "No snapshot generated yet" });
                    return;
                }
                WriteJson(ctx.Response, 200, snap);
                return;
            }

            if (path == "/api/standings/snapshots")
            {
                WriteJson(ctx.Response, 200, _storage.ListSnapshotIndex());
                return;
            }

            if (path.StartsWith("/api/standings/snapshots/", StringComparison.Ordinal))
            {
                string epochStr = path["/api/standings/snapshots/".Length..];
                if (!int.TryParse(epochStr, out int epoch))
                {
                    WriteJson(ctx.Response, 400, new { error = "Invalid epoch number" });
                    return;
                }
                var snap = _storage.LoadSnapshot(epoch);
                if (snap is null)
                {
                    WriteJson(ctx.Response, 404, new { error = $"Epoch {epoch} not found" });
                    return;
                }
                WriteJson(ctx.Response, 200, snap);
                return;
            }

            if (path == "/api/matches")
            {
                int limit = 50;
                if (int.TryParse(ctx.Request.QueryString["limit"], out int parsed))
                    limit = Math.Clamp(parsed, 1, 500);
                WriteJson(ctx.Response, 200, _storage.ReadRecentMatches(limit));
                return;
            }

            if (path.StartsWith("/api/replays/", StringComparison.Ordinal))
            {
                string matchId = path["/api/replays/".Length..];
                string? replayFile = _storage.ResolveReplayFile(matchId);
                if (replayFile is null)
                {
                    WriteJson(ctx.Response, 404, new { error = "Replay not found" });
                    return;
                }
                ctx.Response.StatusCode = 200;
                ctx.Response.ContentType = "application/gzip";
                ctx.Response.AddHeader("Content-Disposition", $"attachment; filename=\"{matchId}.json.gz\"");
                using var fs = File.OpenRead(replayFile);
                ctx.Response.ContentLength64 = fs.Length;
                fs.CopyTo(ctx.Response.OutputStream);
                ctx.Response.OutputStream.Close();
                return;
            }

            WriteJson(ctx.Response, 404, new { error = "Not found" });
        }
        catch (Exception ex)
        {
            try
            {
                WriteJson(ctx.Response, 500, new { error = ex.Message });
            }
            catch
            {
                // Ignore response write errors.
            }
        }
    }

    private static void WriteJson(HttpListenerResponse resp, int statusCode, object payload)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(payload, EloJson.Options));
        resp.StatusCode = statusCode;
        resp.ContentType = "application/json; charset=utf-8";
        resp.ContentLength64 = bytes.Length;
        resp.OutputStream.Write(bytes);
        resp.OutputStream.Close();
    }

    public void Dispose()
    {
        _cts?.Cancel();
        if (_listener.IsListening)
            _listener.Stop();
        _listener.Close();
        try { _loopTask?.Wait(TimeSpan.FromSeconds(2)); } catch { }
        _cts?.Dispose();
    }
}
