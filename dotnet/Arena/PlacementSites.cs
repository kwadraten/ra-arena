using System.Globalization;

namespace RaArena;

// Each available building type gets one type:lane:keys row. Five hex digits per (y*512+x).
internal static class PlacementSites
{
    internal static PlacementIndex Parse(string row, List<Production> production, List<NativeOrder> orders, List<PlacementIndex> prior)
    {
        var fields = row.Split(':');
        if (fields.Length != 3 || fields[1] is not ("building" or "defense") ||
            !(production.Any(q => q.Type == fields[0] && q.Category == fields[1] && q.State != "queued") ||
              orders.Any(a => a.Kind == "produce" && a.Type == fields[0] && a.Category == fields[1])) ||
            prior.Any(r => r.Type == fields[0]) || fields[2].Length % 5 != 0)
            throw new InvalidDataException("Invalid placement lane");
        var keys = new int[fields[2].Length / 5];
        int previous = -1;
        for (int i = 0; i < fields[2].Length; i += 5)
        {
            if (!int.TryParse(fields[2].AsSpan(i, 5), NumberStyles.AllowHexSpecifier,
                    CultureInfo.InvariantCulture, out int key) || key == 0 || key <= previous || key >= 512 * 512)
                throw new InvalidDataException("Invalid placement cell");
            keys[i / 5] = previous = key;
        }
        return new(fields[0], fields[1], keys);
    }

    internal static BotAction? Resolve(BotView view, string token, string type, int x, int y)
    {
        var sites = view.Placeable?.FirstOrDefault(s => s.Type == type);
        if (sites is null || Array.BinarySearch(sites.Keys, y * 512 + x) < 0 ||
            !view.Production.Any(q => q.Type == type && q.Category == sites.Category && q.State == "ready"))
            return null;
        return new(token, "place", X: x, Y: y, Type: type, Category: sites.Category);
    }
}
