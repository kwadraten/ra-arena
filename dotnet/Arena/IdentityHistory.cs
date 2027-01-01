namespace RaArena;

internal readonly record struct NativeJob(int Id, int Start, string Category, string Type, string State, int Product);
internal readonly record struct NativeChange(int Frame, int From, int To, string Kind);

// One instance per round and seat. Never consult the contact alias table.
internal sealed class IdentityHistory
{
    private HashSet<int> _previous = [];
    private int _frame, _tick = -1;

    internal IdentityEvent[] Project(NativeView view, int tick, HashSet<int> active,
        Dictionary<int, string> aliases)
    {
        var events = new List<IdentityEvent>();
        bool gap = view.Changes is null || tick != _tick + 1 || (_tick >= 0 && view.Frame <= _frame);
        events.Add(new(gap ? "gap" : _tick < 0 ? "snapshot" : "interval", _tick < 0 ? view.Frame : _frame));
        if (!gap && view.Changes is { Length: > 0 } changes)
        {
            var sources = new HashSet<int>();
            var destinations = new HashSet<int>();
            foreach (var change in changes)
            {
                bool conversion = change.Kind is "deploy" or "undeploy";
                bool gained = change.Kind == "gained";
                if (change.Frame <= _frame || change.Frame > view.Frame ||
                    (change.From == 0) != gained || (change.To != 0) != (conversion || gained) ||
                    !gained && (!_previous.Contains(change.From) || active.Contains(change.From) || !sources.Add(change.From)) ||
                    change.To != 0 && (!active.Contains(change.To) || !destinations.Add(change.To)))
                    throw new InvalidDataException("Invalid own identity endpoints or interval");
                events.Add(new(conversion ? "transformed" : change.Kind, change.Frame,
                    gained ? null : aliases[change.From], change.To == 0 ? null : aliases[change.To],
                    conversion ? change.Kind : null));
            }
        }
        _previous = active;
        _frame = view.Frame;
        _tick = tick;
        return events.ToArray();
    }
}
