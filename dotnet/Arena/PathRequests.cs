using System.Globalization;

namespace RaArena;

internal static partial class BotProtocol
{
    // The alias, tick and *specific* capability have already been checked.
    // A path never authorizes object clicks or extends visibility.
    private static BotAction? ResolvePath(BotView view, string token, string[] fields)
    {
        int size = (fields.Length - 4) / 2;
        if (fields.Length % 2 != 0 || size is < 2 or > MaxPathPoints) return null;
        Span<(int X, int Y)> points = stackalloc (int, int)[MaxPathPoints];
        for (int i = 0; i < size; ++i)
        {
            if (!int.TryParse(fields[4 + i * 2], NumberStyles.None, CultureInfo.InvariantCulture, out int x) ||
                !int.TryParse(fields[5 + i * 2], NumberStyles.None, CultureInfo.InvariantCulture, out int y) ||
                !ValidCell(x, y) || points[..i].Contains((x, y)) ||
                view.ExploredTerrain is null && !view.Terrain.Any(t => t.X == x && t.Y == y))
                return null;
            points[i] = (x, y);
        }
        return new(token, fields[2], fields[3], points[0].X, points[0].Y);
    }

    // Keep the public single-cell model and binary views unchanged. Only
    // called on actions resolved against the current view.
    internal static (int X, int Y)[]? PathTail(BotAction request)
    {
        if (ParameterShape(request.Kind) != "path") return null;
        string[] fields = request.Id.Split(':');
        var points = new (int, int)[(fields.Length - 6) / 2];
        for (int i = 0; i < points.Length; ++i)
            points[i] = (int.Parse(fields[6 + 2 * i], CultureInfo.InvariantCulture),
                         int.Parse(fields[7 + 2 * i], CultureInfo.InvariantCulture));
        return points;
    }

    // The first leg is an ordinary command. Native planning nodes at
    // identical coordinates in a frame share every subsequent click.
    internal sealed class PathBatch
    {
        private readonly Dictionary<(int, int), (string, (int, int))?> _successors = new();

        public bool Include(BotAction request)
        {
            var points = PathTail(request)!;
            for (int i = 0; i < points.Length; ++i)
            {
                (string, (int, int))? next = i + 1 < points.Length ? (request.Kind, points[i + 1]) : null;
                if (_successors.TryGetValue(points[i], out var prior) && prior != next) return false;
            }
            for (int i = 0; i < points.Length; ++i)
            {
                _successors[points[i]] = i + 1 < points.Length ? (request.Kind, points[i + 1]) : null;
            }
            return true;
        }
    }
}
