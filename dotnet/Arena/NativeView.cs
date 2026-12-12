using System.Buffers.Binary;
using System.Globalization;
using System.Text;

namespace RaArena;

internal enum Phase { NotReady, Playing, Win, Loss, Draw }

internal sealed record NativeUnit(int Id, int X, int Y, string? Category = null,
                                  string? Code = null, int? Hp = null, int? MaxHp = null, string? Mode = null,
                                  int? Cargo = null, int? Occupants = null, int? Capacity = null, int? Veterancy = null);
internal sealed record Economy(int Credits, int PowerOutput, int PowerDrain);
internal sealed record SkirmishProof(int Opponents, int Hard);
/// `Object` is the first live terrain object's type (trees), `Overlay` a
/// non-resource overlay type (walls, rocks, crates); both only with `mapObjects`.
internal sealed record TerrainCell(int X, int Y, int Kind, bool? Gems = null, string? Object = null, string? Overlay = null);
internal sealed record Production(string Category, string Type, int Progress, string State, int Queued);
internal sealed record NativeEnemy(int Id, int X, int Y, string Category, string Type, int Health,
                                   int? Capacity = null, string? Owner = null, int? Veterancy = null,
                                   string? Mode = null, int? Cargo = null, int? Occupants = null);
/// One seat on the scoreboard every human player sees: unique house name,
/// country, human/AI driver, defeat state, and the observing seat itself.
internal sealed record NativePlayer(string Name, string? Country, bool Human, bool Defeated, bool Own);
internal sealed record BotPlayer(string Name, string? Country, bool Human, bool Defeated, bool Own);
internal sealed record NativeOrder(string Kind, int Subject, int Arg1, int Arg2,
                                  string? Type = null, string? Category = null);
internal sealed record BotUnit(string Id, int X, int Y, string? Category,
                                string? Type, int? Health, string? Mode = null, string[]? Capabilities = null,
                                int? Cargo = null, int? Occupants = null, int? Capacity = null, string? Owner = null,
                                int? Veterancy = null);
internal sealed record ExploredRow(int Y, int X, string Cells);
internal sealed record BotAction(string Id, string Kind, string? Unit = null, int? X = null, int? Y = null,
                                 string? Type = null, string? Category = null, string? Target = null);
internal sealed record BotView(int Tick, int Frame, int[] Rally, BotUnit[] Units, Economy? Economy,
                               BotUnit[] Buildings, TerrainCell[] Terrain, BotUnit[] Enemies,
                                BotAction[] Actions, Production[] Production, BotUnit[] NeutralBuildings,
                                int MaxOrdersPerStep = 1, BotSuperWeapon[]? Superweapons = null,
                                BotPlayer[]? Players = null, BotUnit[]? Allies = null, ExploredRow[]? ExploredTerrain = null,
                                BotSuperWeaponTimer[]? SuperweaponTimers = null);

/// A controller's copy of one seat's visible terrain for VERA `terrainDelta`
/// views: `t` rows add or change a cell, `r` rows remove one. The parser
/// applies a view's rows, then treats the mirror as that view's full terrain,
/// so visibility proofs are unchanged.
internal sealed class TerrainMirror
{
    private readonly SortedDictionary<(int Y, int X), TerrainCell> _cells = new();
    private readonly HashSet<(int, int)> _touched = new();

    internal void Begin() => _touched.Clear();

    internal void Set(TerrainCell cell)
    {
        if (!_touched.Add((cell.Y, cell.X))) throw new InvalidDataException("Duplicate terrain cell");
        _cells[(cell.Y, cell.X)] = cell;
    }

    internal void Remove(int x, int y)
    {
        if (!_touched.Add((y, x)) || !_cells.Remove((y, x)))
            throw new InvalidDataException("VERA terrain delta removes an unknown cell");
    }

    /// Terrain in (y, x) order, the order the host writes full views.
    internal Dictionary<(int, int), TerrainCell> Cells() => _cells.Values.ToDictionary(c => (c.X, c.Y));
}

// A newly visible object gets a fresh alias after it disappears. Bot memory
// may keep its last public observation but cannot track anything in the fog.
internal sealed class EnemyAliases
{
    private readonly Dictionary<int, string> _live = new();
    private int _next, _nextNeutral, _nextAlly;

    internal void Refresh(NativeEnemy[] enemies, NativeEnemy[] neutral, NativeEnemy[]? allies = null)
    {
        var visibleIds = enemies.Concat(neutral).Concat(allies ?? []).Select(e => e.Id).ToHashSet();
        foreach (int id in _live.Keys.Where(id => !visibleIds.Contains(id)).ToArray())
            _live.Remove(id);
        foreach (var enemy in enemies)
        {
            if (!_live.TryGetValue(enemy.Id, out string? id) || id[0] != 'e')
                _live[enemy.Id] = $"e{++_next}";
        }
        foreach (var building in neutral)
        {
            if (!_live.TryGetValue(building.Id, out string? id) || id[0] != 'n')
                _live[building.Id] = $"n{++_nextNeutral}";
        }
        foreach (var ally in allies ?? [])
        {
            if (!_live.TryGetValue(ally.Id, out string? id) || id[0] != 'l')
                _live[ally.Id] = $"l{++_nextAlly}";
        }
    }

    public string this[int id] => _live[id];
}

internal sealed record NativeView(int Frame, Phase Phase, int Ack,
                                  NativeUnit[] Units, Economy? Economy, TerrainCell[] Terrain,
                                  NativeOrder[] Orders, NativeEnemy[] Enemies,
                                   Production[] Production, int SdkVersion, NativeEnemy[] NeutralBuildings,
                                    SkirmishProof? Skirmish, Dictionary<int, string[]>? Capabilities = null,
                                    BotSuperWeapon[]? Superweapons = null, NativePlayer[]? Players = null,
                                    NativeEnemy[]? Allies = null, ExploredRow[]? ExploredTerrain = null,
                                    BotSuperWeaponTimer[]? SuperweaponTimers = null)
{
    internal const int FileCap = 500_000;

    public static NativeView? Read(string work)
    {
        try
        {
            byte[] bytes;
            using (var input = new FileStream(Path.Combine(work, "arena-view.txt"), FileMode.Open,
                       FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            {
                long size = input.Length;
                if (size is < 1 or > FileCap)
                    throw new InvalidDataException("Invalid native snapshot length");
                bytes = new byte[(int)size];
                input.ReadExactly(bytes);
            }
            return Parse(bytes, requireVera: false);
        }
        catch (FileNotFoundException) { return null; }
        catch (IOException ex) when (ex.HResult == unchecked((int)0x80070020)) { return null; }
    }

    public static NativeView Parse(byte[] bytes, bool? requireVera = null)
    {
        if (bytes.Length is < 1 or > FileCap || bytes[^1] != '\n' ||
            bytes.Any(b => b < 32 && b is not (9 or 10 or 13) || b > 126))
            throw new InvalidDataException("Native snapshot must be a bounded ASCII TSV file");
        return ParseText(Encoding.ASCII.GetString(bytes), requireVera);
    }

    internal static NativeView ParseVera(ReadOnlySpan<char> text, bool terrainGems = false, TerrainMirror? mirror = null,
        bool mapObjects = false)
    {
        if (text.Length is < 1 or > FileCap || text[^1] != '\n')
            throw new InvalidDataException("Native snapshot must be a bounded ASCII TSV file");
        foreach (char c in text)
            if (c < ' ' && c is not ('\t' or '\n') || c > '~')
                throw new InvalidDataException("VERA snapshots require ASCII and LF");
        return ParseText(text.ToString(), requireVera: true, terrainGems, mirror, mapObjects);
    }

    private static NativeView ParseText(string text, bool? requireVera, bool terrainGems = false, TerrainMirror? mirror = null,
        bool mapObjects = false)
    {
        string[] rows = text.Split('\n');
        string[] head = Fields(rows[0]);
        if (head is not ["YR1" or "VR1", var frameRaw, var phaseRaw, var ackRaw])
            throw new InvalidDataException("Unsupported native bridge header");
        bool vera = head[0] == "VR1";
        if (requireVera is { } required && required != vera)
            throw new InvalidDataException("Snapshot header does not match the engine backend");
        if (vera && (text.Contains('\r') || rows.Length < 3 || rows[1] is not ("v\t5" or "v\t6")))
            throw new InvalidDataException("VERA snapshots require LF and a supported version line");
        int sdk = vera ? rows[1][2] - '0' : 0;
        bool yr6 = !vera && rows.Length >= 3 && rows[1] == "v\t6";
        if (yr6 && text.Contains('\r'))
            throw new InvalidDataException("YR1 v6 snapshots require LF");
        if (yr6) sdk = 6;
        bool strict = vera || yr6;
        // Gem-marked terrain rows exist only where the launch option was negotiated:
        // the YR v6 bridge flag file, or a VERA host that advertised terrain-gems.
        bool gemRows = yr6 || vera && terrainGems && sdk == 6;
        var capabilities = new Dictionary<int, string[]>();
        var superweapons = new Dictionary<string, BotSuperWeapon>(StringComparer.Ordinal);
        var superweaponTimers = new Dictionary<string, BotSuperWeaponTimer>(StringComparer.Ordinal);
        Phase phase = phaseRaw switch
        {
            "not_ready" => Phase.NotReady,
            "playing" => Phase.Playing,
            "win" => Phase.Win,
            "loss" => Phase.Loss,
            "draw" => Phase.Draw,
            _ => throw new InvalidDataException("Unknown native phase"),
        };
        var controllable = new Dictionary<int, NativeUnit>();
        var detailed = new Dictionary<int, NativeUnit>();
        var land = new Dictionary<(int, int), TerrainCell>();
        var allies = new Dictionary<int, NativeEnemy>();
        SortedDictionary<int, ExploredRow>? explored = null;
        var enemy = new Dictionary<int, NativeEnemy>();
        var neutral = new Dictionary<int, NativeEnemy>();
        var players = new List<NativePlayer>();
        var production = new List<Production>();
        var productionKeys = new HashSet<(string Category, string Type)>();
        var orders = new List<NativeOrder>();
        var uniqueOrders = new HashSet<NativeOrder>();
        Economy? economy = null;
        SkirmishProof? skirmish = null;
        mirror?.Begin();
        foreach (string row in rows[(strict ? 2 : 1)..^1])
        {
            if (phase != Phase.Playing)
                throw new InvalidDataException("Non-playing snapshots cannot carry player state");
            var fields = Fields(row);
            switch (fields)
            {
                case ["u", var id, var x, var y]:
                {
                    var unit = new NativeUnit(Natural(id), Natural(x, 511), Natural(y, 511));
                    if (strict && unit.Id == 0 || !controllable.TryAdd(unit.Id, unit))
                        throw new InvalidDataException("Duplicate controllable unit");
                    break;
                }
                case ["o", var id, var x, var y, var category, var code, var hp, var maxHp, .. var tail]:
                {
                    // Bounded trailing fields, any order: "repair" marks a
                    // repair-mode IFV; "cargo" + count is the visible bale
                    // load of an own harvester (both engines emit it).
                    string? mode = null;
                    int? cargo = null, occupants = null, capacity = null, veterancy = null;
                    for (int i = 0; i < tail.Length; i++)
                    {
                        if (tail[i] == "repair" && mode is null && category == "vehicle" && code == "FV")
                            mode = "repair";
                        else if (tail[i] == "garrison" && vera && mapObjects && capacity is null && category == "building" &&
                                 i + 2 < tail.Length && Count(tail[i + 1]) is { } inside && Count(tail[i + 2]) is { } room &&
                                 inside <= room)
                        {
                            (occupants, capacity) = (inside, room);
                            i += 2;
                        }
                        else if (tail[i] == "cargo" && cargo is null && category is "vehicle" or "naval" &&
                                 i + 1 < tail.Length && int.TryParse(tail[i + 1], NumberStyles.None,
                                     CultureInfo.InvariantCulture, out int load) && load is >= 0 and <= 999)
                        {
                            cargo = load;
                            i++;
                        }
                        else if (tail[i] == "veterancy" && vera && veterancy is null && category != "building" &&
                                 i + 1 < tail.Length && tail[i + 1] is "0" or "1" or "3")
                        {
                            veterancy = tail[++i][0] - '0';
                        }
                        else throw new InvalidDataException("Unknown friendly object trailing field");
                    }
                    if (!ObjectCategory(category) || !TypeToken(code))
                        throw new InvalidDataException("Unknown friendly object category or type");
                    var unit = new NativeUnit(Natural(id), Natural(x, 511), Natural(y, 511),
                        category, code, Natural(hp), Natural(maxHp), mode, cargo, occupants, capacity, veterancy);
                    if (unit.Hp <= 0 || unit.MaxHp <= 0 || strict && unit.Id == 0 || !detailed.TryAdd(unit.Id, unit))
                        throw new InvalidDataException("Invalid or duplicate friendly object");
                    break;
                }
                case ["p", var credits, var output, var drain] when economy is null:
                    economy = new(Integer(credits), Integer(output), Integer(drain));
                    break;
                case ["t", var x, var y, var kind, .. var extra]:
                {
                    // Optional marks, fixed order: gems, object NAME, overlay NAME.
                    int at = 0;
                    bool? gems = null;
                    string? obj = null, overlay = null;
                    if (at < extra.Length && extra[at] == "gems" && gemRows && kind == "5") { gems = true; at++; }
                    if (mapObjects && vera && at + 1 < extra.Length && extra[at] == "object" && TypeToken(extra[at + 1])) { obj = extra[at + 1]; at += 2; }
                    if (mapObjects && vera && at + 1 < extra.Length && extra[at] == "overlay" && TypeToken(extra[at + 1])) { overlay = extra[at + 1]; at += 2; }
                    if (at != extra.Length) throw new InvalidDataException("Unknown or malformed native snapshot field");
                    var cell = new TerrainCell(Natural(x, 511), Natural(y, 511), Natural(kind, 11), gems, obj, overlay);
                    if (mirror is not null) mirror.Set(cell);
                    else if (!land.TryAdd((cell.X, cell.Y), cell))
                        throw new InvalidDataException("Duplicate terrain cell");
                    break;
                }
                case ["r", var x, var y] when mirror is not null:
                    mirror.Remove(Natural(x, 511), Natural(y, 511));
                    break;
                case ["v", "2" or "3" or "4"] when sdk == 0:
                    sdk = fields[1][0] - '0';
                    break;
                case ["s", var opponents, var hard] when !vera && skirmish is null:
                    skirmish = new(Natural(opponents, 7), Natural(hard, 7));
                    if (skirmish.Hard > skirmish.Opponents)
                        throw new InvalidDataException("Invalid native skirmish participants");
                    break;
                case ["q", var category, var code, var progress, var state, var queued]:
                {
                    if (!ProductionCategory(category) || !TypeToken(code)
                        || state is not ("building" or "paused" or "ready" or "queued"))
                        throw new InvalidDataException("Invalid production queue record");
                    int pct = Natural(progress, 100), count = Natural(queued, 8192);
                    if (!productionKeys.Add((category, code)) ||
                        (state == "ready" && pct != 100) || (state == "queued" && (pct != 0 || count == 0)))
                        throw new InvalidDataException("Invalid queue state or duplicate production record");
                    production.Add(new(category, code, pct, state, count));
                    break;
                }
                case ["L", var id, var x, var y, var category, var code, var hp, var owner, var rank,
                      var mode, var cargo, var occupants, var capacity] when vera:
                {
                    int? OptionalCount(string raw) => raw == "-1" ? null : Natural(raw, 8192);
                    var ally = new NativeEnemy(Natural(id), Natural(x, 511), Natural(y, 511), category, code,
                        Natural(hp, 100), OptionalCount(capacity), owner, category == "building" ? null : Natural(rank, 3),
                        mode == "-" ? null : mode, OptionalCount(cargo), OptionalCount(occupants));
                    if (ally.Id == 0 || ally.Health % 5 != 0 || !ObjectCategory(category) || !TypeToken(code) ||
                        !HouseName(owner) || rank is not ("0" or "1" or "3") || mode is not ("-" or "repair") ||
                        ally.Occupants > ally.Capacity || (ally.Occupants is null) != (ally.Capacity is null) ||
                        !allies.TryAdd(ally.Id, ally))
                        throw new InvalidDataException("Invalid allied contact");
                    break;
                }
                case ["M"] when vera && explored is null:
                    explored = new();
                    break;
                case ["m", var y, var x, var cells] when vera && explored is not null:
                {
                    var mapRow = new ExploredRow(Natural(y, 511), Natural(x, 511), cells);
                    if (cells.Length == 0 || cells.Length > 512 - mapRow.X ||
                        cells.Any(ch => ch is not (>= '0' and <= '9' or 'a' or 'b' or 'f' or >= 'g' and <= 'r')) ||
                        !explored.TryAdd(mapRow.Y, mapRow))
                        throw new InvalidDataException("Invalid explored map row");
                    break;
                }
                case ["e" or "n", var id, var x, var y, var category, var code, var health, .. var more]:
                {
                    bool isNeutral = fields[0] == "n";
                    int? room = null;
                    string? owner = null;
                    bool bad = false;
                    for (int i = 0; i < more.Length && !bad;)
                    {
                        if (more[i] == "garrison" && vera && mapObjects && room is null &&
                            category == "building" && i + 1 < more.Length && Count(more[i + 1]) is { } cap)
                        {
                            room = cap;
                            i += 2;
                        }
                        else if (more[i] == "owner" && vera && owner is null &&
                                 i + 1 < more.Length && HouseName(more[i + 1]))
                        {
                            owner = more[i + 1];
                            i += 2;
                        }
                        else bad = true;
                    }
                    if (bad || !ObjectCategory(category) || !TypeToken(code) || isNeutral && category != "building")
                        throw new InvalidDataException("Invalid visible contact record");
                    var obj = new NativeEnemy(Natural(id), Natural(x, 511), Natural(y, 511),
                                              category, code, Natural(health, 100), room, owner);
                    if (obj.Health % 5 != 0 || strict && obj.Id == 0 || !(isNeutral ? neutral : enemy).TryAdd(obj.Id, obj))
                        throw new InvalidDataException("Invalid or duplicate visible contact");
                    break;
                }
                case ["P", var pName, var pCountry, var pKind, var pState, var pOwn] when vera:
                {
                    if (!HouseName(pName) || pKind is not ("human" or "ai") ||
                        pState is not ("alive" or "defeated") || pOwn is not ("own" or "other") ||
                        pCountry != "-" && !HouseName(pCountry) || players.Count >= 16 ||
                        players.Any(p => p.Name == pName))
                        throw new InvalidDataException("Invalid player roster record");
                    players.Add(new(pName, pCountry == "-" ? null : pCountry,
                                    pKind == "human", pState == "defeated", pOwn == "own"));
                    break;
                }
                case ["a", ..]:
                {
                    var order = ParseOrder(fields, vera, sdk);
                    if (uniqueOrders.Add(order)) orders.Add(order);
                    else if (strict) throw new InvalidDataException("Duplicate native action");
                    break;
                }
                case ["c", var id, var raw] when sdk == 6:
                {
                    string[] kinds = raw.Split(',');
                    if (!ValidCapabilityRow(kinds) || capabilities.Count >= 1024 ||
                        !capabilities.TryAdd(Natural(id), kinds))
                        throw new InvalidDataException("Invalid parameterized action capability");
                    break;
                }
                case ["w", var code, "cell" or "none"] when sdk == 6:
                    if (!TypeToken(code) || code.Contains(':') || superweapons.Count >= 128 ||
                        !superweapons.TryAdd(code, new(code, fields[2])))
                        throw new InvalidDataException("Invalid superweapon capability");
                    break;
                case ["W", var timerCode, "charging" or "paused" or "ready" or "idle" or "draining", var frames]
                    when vera && sdk == 6:
                    if (!TypeToken(timerCode) || timerCode.Contains(':') || superweaponTimers.Count >= 128 ||
                        !superweaponTimers.TryAdd(timerCode, new(timerCode, fields[2], Natural(frames))))
                        throw new InvalidDataException("Invalid superweapon timer");
                    break;
                default:
                    // Unknown bridge fields are never forwarded, even accidentally.
                    throw new InvalidDataException("Unknown or malformed native snapshot field");
            }
        }
        // Terminal views carry no rows, so the mirror only stands in for playing views.
        if (mirror is not null && phase == Phase.Playing) land = mirror.Cells();
        if (controllable.Count > 1024 || detailed.Count > 1024 || orders.Count > 4096 || land.Count > 4096
            || enemy.Count + neutral.Count > 512 || allies.Count > 1024 || production.Count > 1024)
            throw new InvalidDataException("Native observation exceeds bounds");
        if (vera && (orders.Count > 1800 || orders.Count(o => IsObjectAction(o.Kind)) > 384 ||
                     orders.Count(o => o.Kind is "board" or "repair_vehicle") > 64 ||
                     orders.Count(o => o.Kind == "force_attack") > 256 ||
                     orders.Count(o => o.Kind == "place") > 128))
            throw new InvalidDataException("VERA actions exceed bounds");
        if (yr6 && (orders.Count(o => o.Kind == "detonate") > 128 || orders.Count(o => o.Kind == "sell_wall") > 128 ||
            orders.Count(o => IsObjectAction(o.Kind) && o.Kind != "detonate") > 384 ||
            orders.Count(o => o.Kind is "board" or "repair_vehicle") > 64 || orders.Count(o => o.Kind == "force_attack") > 256))
            throw new InvalidDataException("YR1 v6 actions exceed bounds");
        if (vera && production.Where(q => q.State != "queued").GroupBy(q => q.Category).Any(g => g.Count() != 1))
            throw new InvalidDataException("Multiple VERA production heads in one lane");
        if (sdk == 0 && (production.Count > 0 || enemy.Count > 0 ||
                        orders.Any(o => o.Kind is not ("move" or "attack_move"))))
            throw new InvalidDataException("Extended native state without an SDK version");
        if (sdk < 3 && (skirmish is not null || neutral.Count > 0 || orders.Any(o => o.Kind is
            "force_attack" or "force_attack_target" or "capture" or "engineer_repair" or "disguise" or "infiltrate")))
            throw new InvalidDataException("Special action without native policy v3");
        if (sdk < 4 && (detailed.Values.Any(u => u.Mode is not null || u.Cargo is not null) ||
                        orders.Any(o => o.Kind is "board" or "unload" or "repair_vehicle")))
            throw new InvalidDataException("Transport record without native SDK v4");
        foreach (var unit in controllable.Values)
        {
            if (strict && !detailed.ContainsKey(unit.Id))
                throw new InvalidDataException("Native controllable object has no metadata");
            if (detailed.TryGetValue(unit.Id, out var meta) &&
                (meta.Category == "building" || meta.X != unit.X || meta.Y != unit.Y))
                throw new InvalidDataException("Inconsistent controllable object metadata");
            detailed.TryAdd(unit.Id, unit);
        }
        if (enemy.Keys.Any(id => detailed.ContainsKey(id) || neutral.ContainsKey(id)) ||
            neutral.Keys.Any(detailed.ContainsKey) ||
            allies.Keys.Any(id => detailed.ContainsKey(id) || enemy.ContainsKey(id) || neutral.ContainsKey(id)))
            throw new InvalidDataException("Conflicting object ownership in exported view");
        // The trusted DLL applies object-level visibility (including cloak and
        // disguise). Check its cell also occurs in the visible terrain projection.
        var proved = enemy.Values.Where(e => land.ContainsKey((e.X, e.Y))).ToArray();
        var provedNeutral = neutral.Values.Where(e => land.ContainsKey((e.X, e.Y))).ToArray();
        if (strict && (proved.Length != enemy.Count || provedNeutral.Length != neutral.Count))
            throw new InvalidDataException("Native contacts lack terrain visibility proof");
        var provedIds = proved.Concat(provedNeutral).Select(e => e.Id).ToHashSet();
        bool TargetSight(int id) => provedIds.Contains(id) ||
            detailed.TryGetValue(id, out var own) && land.ContainsKey((own.X, own.Y));
        bool OwnBuilding(int id) => detailed.TryGetValue(id, out var b) && b.Category == "building";
        bool EnemyBuilding(int id) => enemy.TryGetValue(id, out var b) && b.Category == "building";
        foreach (var (actor, kinds) in capabilities)
            if (kinds.Any(k => k is "set_rally" or "primary_factory" or "power_toggle" or "set_archive" ? !OwnBuilding(actor) : !controllable.ContainsKey(actor)))
                throw new InvalidDataException("Unauthorized capability actor");
        foreach (var order in orders)
        {
            int actor = order.Subject, target = order.Arg1;
            bool infantry = controllable.ContainsKey(actor) && detailed[actor].Category == "infantry";
            bool allowed = order.Kind switch
            {
                "harvest" when vera => controllable.ContainsKey(actor) && land.ContainsKey((order.Arg1, order.Arg2)),
                "move" or "attack_move" or "harvest" or "deploy" =>
                    controllable.ContainsKey(actor),
                "attack" => controllable.ContainsKey(actor) && enemy.ContainsKey(target),
                "force_attack" => controllable.ContainsKey(actor) && land.ContainsKey((order.Arg1, order.Arg2)),
                "force_attack_target" => controllable.ContainsKey(actor) && actor != target &&
                    (enemy.ContainsKey(target) || neutral.ContainsKey(target) || OwnBuilding(target)
                     || controllable.ContainsKey(target)),
                "capture" => infantry && (EnemyBuilding(target) || neutral.ContainsKey(target)),
                "engineer_repair" => infantry && OwnBuilding(target) &&
                    (!vera || detailed[target].Hp < detailed[target].MaxHp),
                "board" => actor != target && controllable.ContainsKey(actor) && controllable.ContainsKey(target)
                    && detailed[target].Category is "vehicle" or "naval" or "aircraft",
                "unload" => sdk == 6 && OwnBuilding(actor) || controllable.ContainsKey(actor) && detailed[actor].Category is "vehicle" or "naval" or "aircraft",
                "sell_wall" => land.ContainsKey((order.Arg1, order.Arg2)),
                "detonate" => TargetSight(target),
                "repair_vehicle" => actor != target && controllable.ContainsKey(actor)
                    && detailed[actor].Mode == "repair" && detailed.TryGetValue(target, out var damaged)
                    && damaged.Category is "vehicle" or "naval" && damaged.Hp < damaged.MaxHp,
                "infiltrate" => infantry && EnemyBuilding(target),
                "disguise" => infantry && enemy.TryGetValue(target, out var inf) && inf.Category == "infantry",
                "repair" when vera => OwnBuilding(actor) && detailed[actor].Hp < detailed[actor].MaxHp,
                "repair" or "sell" => OwnBuilding(actor),
                "place" => production.Any(q => q.State == "ready" && q.Type == order.Type &&
                                                q.Category == order.Category),
                "hold" when vera => production.Any(q => q.Type == order.Type && q.Category == order.Category && q.State is "building" or "paused"),
                "resume" when vera => production.Any(q => q.Type == order.Type && q.Category == order.Category && q.State == "paused"),
                "cancel" when vera => productionKeys.Contains((order.Category!, order.Type!)),
                "produce" or "hold" or "resume" or "cancel" => true,
                _ => false,
            };
            if (!allowed || strict && IsObjectAction(order.Kind) && !TargetSight(target))
                throw new InvalidDataException("Unauthorized native action reference");
        }
        orders.RemoveAll(o => IsObjectAction(o.Kind) && !detailed.ContainsKey(o.Arg1) && !provedIds.Contains(o.Arg1));
        if (players.Count > 0)
        {
            if (players.Count(p => p.Own) != 1)
                throw new InvalidDataException("Player roster must mark exactly one own seat");
            var rivals = players.Where(p => !p.Own).Select(p => p.Name).ToHashSet(StringComparer.Ordinal);
            if (enemy.Values.Concat(allies.Values).Any(e => e.Owner is null || !rivals.Contains(e.Owner)) ||
                neutral.Values.Any(e => e.Owner is null || players.Any(p => p.Name == e.Owner)))
                throw new InvalidDataException("Contact attribution does not match player roster");
        }
        else if (enemy.Values.Concat(neutral.Values).Concat(allies.Values).Any(e => e.Owner is not null))
            throw new InvalidDataException("Contact attribution requires a player roster");
        if (allies.Count != 0 && explored is null)
            throw new InvalidDataException("Allied contacts require the map knowledge extension");
        return new(Natural(frameRaw), phase, Natural(ackRaw), detailed.Values.ToArray(), economy,
                     land.Values.ToArray(), orders.ToArray(), proved, production.ToArray(), sdk, provedNeutral, skirmish,
                     capabilities, sdk == 6 ? superweapons.Values.ToArray() : null,
                     players.Count > 0 ? players.ToArray() : null,
                     explored is null ? null : allies.Values.ToArray(), explored?.Values.ToArray(),
                     superweaponTimers.Count == 0 ? null : superweaponTimers.Values.ToArray());
    }

    private static string[] Fields(string row) => row.TrimEnd('\r').Split('\t');

    private static bool ObjectCategory(string value) => value is "infantry" or "vehicle" or "building" or "aircraft" or "naval";
    /// House names are bounded ASCII tokens (spaces and percent escapes allowed).
    private static bool HouseName(string value) =>
        value.Length is >= 1 and <= 128 && value.All(c => c is >= ' ' and <= '~');
    private static bool ProductionCategory(string value) =>
        value is "building" or "defense" or "infantry" or "vehicle" or "aircraft" or "naval";
    private static bool TypeToken(string value) => value.Length is >= 1 and <= 23 &&
        value.All(c => c is >= '!' and <= '~');
    private static bool IsObjectAction(string kind) => kind is
        "attack" or "force_attack_target" or "capture" or "engineer_repair" or "infiltrate" or "disguise"
         or "board" or "repair_vehicle" or "detonate";

    // VR1 v6 limits one c row independently of the global action vocabulary.
    internal static bool ValidCapabilityRow(string[] kinds) =>
        kinds.Length is > 0 and <= 17 && kinds.All(k => ParameterShape(k) is not null) &&
        kinds.Distinct().Count() == kinds.Length;

    internal static string? ParameterShape(string kind) => BotProtocol.ParameterShape(kind);

    // Request tokens carry only public aliases. Resolve against this exact view,
    // never the seat's historical alias map; actual cell legality belongs to core.
    internal static BotAction? ResolveRequest(BotView view, string token)
    {
        if (token.Length > 96) return null;
        string[] f = token.Split(':');
        if (f.Length < 4 || f[0] != "r" || f[1] != view.Tick.ToString(CultureInfo.InvariantCulture)) return null;
        string kind = f[2], actor = f[3];
        bool Cell(string n, out int value) => int.TryParse(n, NumberStyles.None, CultureInfo.InvariantCulture, out value) && value is >= 0 and <= 511;
        if (kind == "superweapon")
        {
            var sw = view.Superweapons?.FirstOrDefault(w => w.Type == actor);
            if (sw?.Target == "none" && f.Length == 4) return new(token, kind, Type: actor);
            if (sw?.Target == "cell" && f.Length == 6 && Cell(f[4], out int x) && Cell(f[5], out int y))
                return new(token, kind, X: x, Y: y, Type: actor);
            return null;
        }
        var own = view.Units.Concat(view.Buildings).FirstOrDefault(u => u.Id == actor);
        if (own?.Capabilities?.Contains(kind) != true) return null;
        return ParameterShape(kind) switch
        {
            "self" when f.Length == 4 => new(token, kind, actor),
            "cell" when f.Length == 6 && Cell(f[4], out int x) && Cell(f[5], out int y) &&
                (kind is not ("march" or "attack_march") || view.ExploredTerrain is not null ||
                 view.Terrain.Any(t => t.X == x && t.Y == y))
                => new(token, kind, actor, x, y),
            "object" when f.Length == 5 && f[4] != actor && TargetAllowed(f[4]) => new(token, kind, actor, Target: f[4]),
            _ => null,
        };

        bool TargetAllowed(string alias)
        {
            var friendly = view.Units.Concat(view.Buildings).FirstOrDefault(u => u.Id == alias);
            var enemy = view.Enemies.FirstOrDefault(u => u.Id == alias);
            var neutral = view.NeutralBuildings.FirstOrDefault(u => u.Id == alias);
            return kind switch
            {
                "guard_target" => friendly is not null,
                "enter" or "recycle" => friendly?.Category == "building",
                "attack_move_target" => enemy is not null,
                "plant_c4" => enemy?.Category == "building",
                "garrison" => (friendly ?? neutral)?.Category == "building",
                _ => (friendly ?? enemy ?? neutral) is not null,
            };
        }
    }

    private static NativeOrder ParseOrder(string[] fields, bool vera, int sdk)
    {
        if (fields.Length is < 5 or > 7)
            throw new InvalidDataException("Invalid native action length");
        string kind = fields[1];
        string? type = fields.Length >= 6 ? fields[5] : null;
        string? category = fields.Length == 7 ? fields[6] : null;
        int subject = Natural(fields[2]), a = Natural(fields[3]), b = Natural(fields[4]);
        if (type is not null && !TypeToken(type) ||
            category is not null && !ProductionCategory(category))
            throw new InvalidDataException("Invalid native action metadata");
        if (vera)
        {
            bool valid = kind switch
            {
                "produce" or "hold" or "resume" or "cancel" => subject == 0 && a == 0 && b == 0 && fields.Length == 7,
                "place" => subject == 0 && a <= 511 && b <= 511 && (a != 0 || b != 0) && fields.Length == 7 &&
                    category is "building" or "defense",
                "move" or "attack_move" or "harvest" or "force_attack" => subject > 0 && a <= 511 && b <= 511 && fields.Length == 5,
                "sell_wall" => sdk == 6 && subject == 0 && a <= 511 && b <= 511 && fields.Length == 5,
                "detonate" => sdk == 6 && subject == 0 && a > 0 && b == 0 && fields.Length == 5,
                _ when IsObjectAction(kind) => subject > 0 && a > 0 && subject != a && b == 0 && fields.Length == 5,
                "deploy" or "unload" or "repair" or "sell" => subject > 0 && a == 0 && b == 0 && fields.Length == 5,
                _ => false,
            };
            return valid ? new(kind, subject, a, b, type, category) :
                throw new InvalidDataException("Unknown or malformed VERA action");
        }
        if (kind is "produce" or "hold" or "resume" or "cancel")
        {
            string inferred = subject switch
            {
                3 => "aircraft", 7 => "building", 16 => "infantry",
                40 => b != 0 ? "naval" : "vehicle",
                _ => throw new InvalidDataException("Unknown native factory type"),
            };
            if (a > 8192 || b > 1 || (subject != 40 && b != 0) || type is null
                || (category is not null && category != inferred && !(subject == 7 && category == "defense")))
                throw new InvalidDataException("Invalid native factory action");
            return new(kind, subject, a, b, type, category ?? inferred);
        }
        if (sdk == 6 && fields.Length == 5 && subject == 0 &&
            (kind == "sell_wall" && a <= 511 && b <= 511 || kind == "detonate" && a > 0 && b == 0))
            return new(kind, subject, a, b);
        if (kind is "move" or "attack_move" or "harvest" or "place" or "force_attack")
        {
            if (a > 511 || b > 511 || (kind == "force_attack" || sdk == 6 && kind != "place") && fields.Length != 5 ||
                sdk == 6 && kind == "place" && fields.Length != 7 ||
                kind == "place" && (type is null || subject > 8192
                || category is not (null or "building" or "defense")))
                throw new InvalidDataException("Invalid native cell action");
            return new(kind, subject, a, b, type, category ?? (kind == "place" ? "building" : null));
        }
        if ((kind != "detonate" && IsObjectAction(kind) && a > 0 && b == 0 && fields.Length == 5 &&
                (sdk != 6 || subject > 0 && subject != a)) ||
            (kind is "deploy" or "unload" or "repair" or "sell") && a == 0 && b == 0 &&
                (sdk != 6 || subject > 0 && fields.Length is 5 or 7))
            return new(kind, subject, a, b, type, category);
        throw new InvalidDataException("Unknown or malformed native action");
    }

    private static int? Count(string value) =>
        int.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out int n) && n <= 255 ? n : null;

    private static int Integer(string value)
    {
        if (value.Length is < 1 or > 11 ||
            !int.TryParse(value, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out int result))
            throw new InvalidDataException("Invalid native integer");
        return result;
    }

    private static int Natural(string value, int max = int.MaxValue)
    {
        int number = Integer(value);
        if (number < 0 || number > max)
            throw new InvalidDataException("Native value outside permitted range");
        return number;
    }

    public BotView Filter(int tick, int[] rally, Dictionary<int, string> seatAliases, EnemyAliases? enemyAliases = null,
        int maxOrdersPerStep = 1)
    {
        if (Phase != Phase.Playing)
            throw new InvalidOperationException("Cannot export a non-playing view to a bot");
        var unitViews = new List<BotUnit>();
        var buildingViews = new List<BotUnit>();
        var ownById = new Dictionary<int, BotUnit>();
        foreach (var unit in Units)
        {
            if (!seatAliases.TryGetValue(unit.Id, out string? alias))
                seatAliases[unit.Id] = alias = $"u{seatAliases.Count + 1}";
            // The stock client gives a health bar, not the exact hit-point counter.
            int? health = unit.Hp is { } hp && unit.MaxHp is { } max
                ? (int)Math.Clamp(((long)hp * 20 + max / 2) / max, 0, 20) * 5
                : null;
            var obj = new BotUnit(alias, unit.X, unit.Y, unit.Category, unit.Code, health, unit.Mode,
                Capabilities?.GetValueOrDefault(unit.Id), unit.Cargo, unit.Occupants, unit.Capacity, Veterancy: unit.Veterancy);
            ownById.Add(unit.Id, obj);
            (unit.Category == "building" ? buildingViews : unitViews).Add(obj);
        }
        enemyAliases ??= new();
        enemyAliases.Refresh(Enemies, NeutralBuildings, Allies);
        BotUnit ProjectContact(NativeEnemy e) => new(enemyAliases[e.Id], e.X, e.Y, e.Category, e.Type, e.Health, Mode: e.Mode, Cargo: e.Cargo, Occupants: e.Occupants,
            Capacity: e.Capacity, Owner: e.Owner, Veterancy: e.Veterancy);
        var visible = Enemies.Select(ProjectContact).ToArray();
        var neutral = NeutralBuildings.Select(ProjectContact).ToArray();
        var contacts = Enemies.Concat(NeutralBuildings).ToDictionary(e => e.Id, ProjectContact);
        BotAction[] actions = [new("wait", "wait"), .. Orders.Select(Project)];
        return new(tick, Frame, rally, unitViews.ToArray(), Economy, buildingViews.ToArray(),
                     Terrain, visible, actions, Production, neutral, SdkVersion == 6 ? maxOrdersPerStep : 1, Superweapons,
                     Players?.Select(p => new BotPlayer(p.Name, p.Country, p.Human, p.Defeated, p.Own)).ToArray(),
                     Allies?.Select(ProjectContact).ToArray(), ExploredTerrain, SuperweaponTimers);

        BotAction Project(NativeOrder o, int i)
        {
            string id = $"a{tick}_{i}";
            return o.Kind switch
            {
                "produce" or "hold" or "resume" or "cancel" => new(id, o.Kind, Type: o.Type, Category: o.Category),
                "place" => new(id, o.Kind, X: o.Arg1, Y: o.Arg2, Type: o.Type, Category: o.Category),
                "sell_wall" => new(id, o.Kind, X: o.Arg1, Y: o.Arg2),
                _ when IsObjectAction(o.Kind) => TargetAction(id, o),
                "deploy" or "unload" or "repair" or "sell" =>
                    new(id, o.Kind, seatAliases[o.Subject],
                         Type: o.Type ?? (SdkVersion >= 5 ? ownById[o.Subject].Type : null),
                         Category: o.Category ?? (SdkVersion >= 5 ? ownById[o.Subject].Category : null)),
                _ => new(id, o.Kind, seatAliases[o.Subject], o.Arg1, o.Arg2),
            };
        }
        BotAction TargetAction(string id, NativeOrder order)
        {
            var target = ownById.GetValueOrDefault(order.Arg1) ?? contacts[order.Arg1];
            return new(id, order.Kind == "force_attack_target" ? "force_attack" : order.Kind,
                 order.Subject == 0 ? null : seatAliases[order.Subject], target.X, target.Y, Target: target.Id);
        }
    }

    public static void WriteOrder(string root, int seq, NativeOrder order) => WriteBatch(root, seq, [order]);

    public static int WriteBatch(string root, int firstSeq, NativeOrder[] orders)
    {
        if (firstSeq <= 0 || orders.Length is < 1 or > 128) throw new ArgumentException("Invalid native batch");
        int lastSeq = checked(firstSeq + (orders.Length - 1));
        string inbox = Path.Combine(root, "arena-command.txt");
        string temp = Path.Combine(root, $".arena-command-{lastSeq}.tmp");
        bool created = false;
        try
        {
            using (var file = new FileStream(temp, FileMode.CreateNew, FileAccess.Write))
            {
                created = true;
                for (int i = 0; i < orders.Length; i++)
                {
                    var order = orders[i];
                    string kind = order.Kind;
                    if (kind == "superweapon")
                    {
                        if (order.Type is not { } type || !TypeToken(type) || type.Contains(':'))
                            throw new ArgumentException("Invalid native superweapon type");
                        kind += ":" + type;
                    }
                    if (kind.Length is < 1 or > 40 || kind.Any(c => c is < '!' or > '~'))
                        throw new ArgumentException("Invalid native action kind");
                    string data = FormattableString.Invariant(
                        $"{firstSeq + i}\t{kind}\t{order.Subject}\t{order.Arg1}\t{order.Arg2}\n");
                    file.Write(Encoding.ASCII.GetBytes(data));
                }
            }
            File.Move(temp, inbox, overwrite: false);
            return lastSeq;
        }
        finally
        {
            if (created && File.Exists(temp)) File.Delete(temp);
        }
    }
}

internal static class NativeStats
{
    public static Phase? Read(string root, int seat)
    {
        string path = Path.Combine(root, "stats.dmp");
        try
        {
            using var input = new FileStream(path, FileMode.Open, FileAccess.Read,
                                              FileShare.ReadWrite | FileShare.Delete);
            if (input.Length is < 4 or > 1_000_000)
                return null;
            var data = new byte[(int)input.Length];
            input.ReadExactly(data);
            return ReadResult(data, seat);
        }
        catch (IOException) { return null; }
    }

    internal static Phase? ReadResult(byte[] data, int seat)
    {
        var fields = new Dictionary<string, (int Kind, byte[] Value)>();
        for (int p = 4; p < data.Length;)
        {
            if (p + 8 > data.Length)
                return null;
            string key = Encoding.ASCII.GetString(data, p, 4);
            int kind = BinaryPrimitives.ReadUInt16BigEndian(data.AsSpan(p + 4));
            int length = BinaryPrimitives.ReadUInt16BigEndian(data.AsSpan(p + 6));
            int start = p + 8;
            p = start + ((length + 3) & ~3);
            if (p > data.Length)
                return null;
            if ((key is "MYID" or "OOSY" ||
                (key.StartsWith("CMP", StringComparison.Ordinal) || key.StartsWith("NAM", StringComparison.Ordinal)))
                && !fields.TryAdd(key, (kind, data[start..(start + length)])))
                return null;
        }
        ulong? slot = Number("MYID");
        if (slot is null or > 7 || Number("OOSY").GetValueOrDefault() != 0
            || !fields.TryGetValue($"NAM{slot}", out var name))
            return null;
        string expected = $"Arena{seat + 1}";
        if (!new[] { Encoding.ASCII, Encoding.Unicode, Encoding.BigEndianUnicode }.Any(enc =>
                enc.GetString(name.Value).TrimEnd('\0') == expected))
            return null;
        ulong? bits = Number($"CMP{slot}");
        if (bits is null || (bits.Value & 0x1a) != 0)
            return null;
        return (bits.Value & 0x300) switch { 0x100 => Phase.Win, 0x200 => Phase.Loss, _ => null };

        ulong? Number(string tag)
        {
            if (!fields.TryGetValue(tag, out var entry)) return null;
            return (entry.Kind, entry.Value.Length) switch
            {
                (1 or 2, 1) => entry.Value[0],
                (3 or 4, 2) => BinaryPrimitives.ReadUInt16BigEndian(entry.Value),
                (5 or 6, 4) => BinaryPrimitives.ReadUInt32BigEndian(entry.Value),
                _ => null,
            };
        }
    }
}
