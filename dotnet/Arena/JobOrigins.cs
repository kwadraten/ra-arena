namespace RaArena;

// The accepted batch contains at most one command per production lane.
// Keep the index in the original reply, including any refused prefix.
internal sealed class JobOrigins
{
    private readonly Dictionary<(string Lane, string Type, int Frame), OrderResult> _submitted = [];
    private readonly Dictionary<string, OrderResult> _origins = [];

    internal void Remember(BotView view, string[] selected, OrderResult[] results)
    {
        _submitted.Clear();
        foreach (var (id, result) in selected.Zip(results.Where(r => r.Status == "submitted")))
        {
            if (!id.StartsWith('a')) continue;
            if (view.Actions.FirstOrDefault(a => a.Id == id) is { Kind: "produce", Category: { } lane, Type: { } type })
                _submitted[(lane, type, view.Frame + 1)] = result;
        }
    }

    internal void Bind(ProductionJob[] jobs, OrderResult[] results)
    {
        var active = new HashSet<string>();
        for (int i = 0; i < jobs.Length; i++)
        {
            var job = jobs[i];
            if (_submitted.Remove((job.Category, job.Type, job.StartFrame), out var submitted) &&
                results.Any(r => r.Tick == submitted.Tick && r.Index == submitted.Index &&
                    r.Status == "admitted" && r.Event != "OrderRefused"))
                _origins[job.JobId] = submitted;
            if (_origins.TryGetValue(job.JobId, out var origin))
                jobs[i] = job with { Tick = origin.Tick, Index = origin.Index };
            if (job.State is "queued" or "building" or "paused" or "ready") active.Add(job.JobId);
        }
        foreach (var key in _origins.Keys.Where(k => !active.Contains(k)).ToArray()) _origins.Remove(key);
    }
}
