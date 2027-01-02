using System.Buffers.Binary;
using System.Globalization;
using System.Text;
using CandidateGuard = RaArena.BotProtocol.CandidateGuard;
using CandidateShape = RaArena.BotProtocol.CandidateShape;

namespace RaArena;

internal enum Phase { NotReady, Playing, Win, Loss, Draw }

internal sealed record NativeUnit(int Id, int X, int Y, string? Category = null,
                                  string? Code = null, int? Hp = null, int? MaxHp = null, string? Mode = null,
                                  int? Cargo = null, int? Occupants = null, int? Capacity = null, int? Veterancy = null,
                                  int? PassengerSizeUsed = null, string? Mission = null, bool? Moving = null,
                                  int? DestinationX = null, int? DestinationY = null, int? Ammo = null,
                                  int? MaxAmmo = null, bool? Reloading = null, int[]? Riders = null, NativeCombat? Combat = null);
internal sealed record NativeCombat(int Flags, int Facing, int? Turret, int Bits, int Object, int? X, int? Y)
{
    internal bool Has(int mask) => (Flags & mask) != 0;
}
internal sealed record SkirmishProof(int Opponents, int Hard);
internal sealed record NativeEnemy(int Id, int X, int Y, string Category, string Type, int Health,
                                   int? Capacity = null, string? Owner = null, int? Veterancy = null,
                                   string? Mode = null, int? Cargo = null, int? Occupants = null);
/// One seat on the scoreboard every human player sees: unique house name,
/// country, human/AI driver, defeat state, and the observing seat itself.
internal sealed record NativePlayer(string Name, string? Country, bool Human, bool Defeated, bool Own);
internal sealed record NativeOrder(string Kind, int Subject, int Arg1, int Arg2,
                                  string? Type = null, string? Category = null,
                                  (int X, int Y)[]? Waypoints = null);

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
    private readonly Dictionary<int, (string Alias, string? Owner)> _live = new();
    private int _next, _nextNeutral, _nextAlly;

    internal void Refresh(NativeEnemy[] enemies, NativeEnemy[] neutral, NativeEnemy[]? allies = null)
    {
        var visibleIds = enemies.Concat(neutral).Concat(allies ?? []).Select(e => e.Id).ToHashSet();
        foreach (int id in _live.Keys.Where(id => !visibleIds.Contains(id)).ToArray())
            _live.Remove(id);
        RefreshGroup(enemies, 'e', ref _next);
        RefreshGroup(neutral, 'n', ref _nextNeutral);
        RefreshGroup(allies ?? [], 'l', ref _nextAlly);
    }

    private void RefreshGroup(NativeEnemy[] contacts, char prefix, ref int counter)
    {
        foreach (var contact in contacts)
        {
            // Only use the public owner. Legacy views without a roster retain null.
            if (!_live.TryGetValue(contact.Id, out var previous) ||
                previous.Alias[0] != prefix || previous.Owner != contact.Owner)
                _live[contact.Id] = ($"{prefix}{++counter}", contact.Owner);
        }
    }

    internal string? VisibleAlias(int id) => _live.TryGetValue(id, out var item) ? item.Alias : null;
    public string this[int id] => _live[id].Alias;
}

internal sealed record NativeView(int Frame, Phase Phase, int Ack,
                                  NativeUnit[] Units, Economy? Economy, TerrainCell[] Terrain,
                                  NativeOrder[] Orders, NativeEnemy[] Enemies,
                                   Production[] Production, int SdkVersion, NativeEnemy[] NeutralBuildings,
                                    SkirmishProof? Skirmish, Dictionary<int, string[]>? Capabilities = null,
                                    BotSuperWeapon[]? Superweapons = null, NativePlayer[]? Players = null,
                                    NativeEnemy[]? Allies = null, ExploredRow[]? ExploredTerrain = null,
                                    BotSuperWeaponTimer[]? SuperweaponTimers = null,
                                    PublicTimer[]? EnemySuperweaponTimers = null, VisibleProjectile[]? EnemyProjectiles = null,
                                    PlacementIndex[]? Placeable = null, int? Survey = null, int[]? Obstacles = null,
                                    bool IdentityEnabled = false, NativeChange[]? Changes = null, NativeJob[]? Jobs = null)
{
    // VR1 fields generated from protocol/transport/vr1.toml. Do not edit marked fields.
    internal const int FileCap = Vr1Limits.Bytes;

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
        bool mapObjects = false, bool transportCargo = false, bool unitState = false, bool observations = false, bool placeable = false, bool terrainIntel = false, bool identity = false)
    {
        if (text.Length is < 1 or > FileCap || text[^1] != '\n')
            throw new InvalidDataException("Native snapshot must be a bounded ASCII TSV file");
        foreach (char c in text)
            if (c < ' ' && c is not ('\t' or '\n') || c > '~')
                throw new InvalidDataException("VERA snapshots require ASCII and LF");
        return ParseText(text.ToString(), requireVera: true, terrainGems, mirror, mapObjects, transportCargo || unitState, unitState, observations, placeable, terrainIntel, identity);
    }

    private static NativeView ParseText(string text, bool? requireVera, bool terrainGems = false, TerrainMirror? mirror = null,
        bool mapObjects = false, bool transportCargo = false, bool unitState = false, bool observations = false, bool placeable = false, bool terrainIntel = false, bool identity = false)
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
        List<PublicTimer>? publicTimers = null;
        List<VisibleProjectile>? projectiles = null;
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
        List<NativeChange>? changes = null;
        Dictionary<int, NativeJob>? jobs = null;
        bool complete = false;
        var detailed = new Dictionary<int, NativeUnit>();
        var land = new Dictionary<(int, int), TerrainCell>();
        var allies = new Dictionary<int, NativeEnemy>();
        SortedDictionary<int, ExploredRow>? explored = null;
        var enemy = new Dictionary<int, NativeEnemy>();
        var neutral = new Dictionary<int, NativeEnemy>();
        var players = new List<NativePlayer>();
        int? survey = null;
        var sites = new List<PlacementIndex>();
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
            if (complete) throw new InvalidDataException("Rows after identity marker");
            switch (fields)
            {
                case ["Z"] when vera && sdk == 6 && identity:
                    complete = true;
                    break;
                case ["Z", var at, var source, var successor, "deploy" or "undeploy" or "lost" or "gained" or "sold" or "destroyed"] when vera && sdk == 6 && identity:
                    changes ??= [];
                    if (changes.Count >= 2 * Vr1Limits.Own) throw new InvalidDataException("Too many identity changes");
                    changes.Add(new(Natural(at), Natural(source), Natural(successor), fields[4]));
                    break;
                case ["K", var number, var started, var lane, var item, var stage, var product] when vera && sdk == 6 && identity:
                {
                    jobs ??= [];
                    int job = Natural(number), start = Natural(started), delivered = Natural(product);
                    if (job == 0 || start > Natural(frameRaw) || !BotProtocol.ProductionCategory(lane) || !TypeToken(item) ||
                        stage is not ("queued" or "building" or "paused" or "ready" or "placed" or "released" or "cancelled" or "interrupted") ||
                        delivered != 0 && (stage is not ("placed" or "released") || !detailed.ContainsKey(delivered)) ||
                        jobs.Count >= 8192 || !jobs.TryAdd(job, new(job, start, lane, item, stage, delivered)))
                        throw new InvalidDataException("Invalid production job");
                    break;
                }
                case ["G" or "B", var building, .. var members] when vera && sdk == 6 && identity:
                {
                    int key = Natural(building);
                    if (!detailed.TryGetValue(key, out var host) || host.Category != "building" || host.Riders is not null)
                        throw new InvalidDataException("Invalid garrison");
                    // Construction and selling can suppress the public occupancy count.
                    if (fields[0] == "G" && host.Occupants is null) break;
                    if (members.Length > 8192 || host.Occupants is int count && count != members.Length)
                        throw new InvalidDataException("Invalid garrison size");
                    detailed[key] = host with { Riders = members.Select(m => Natural(m)).ToArray() };
                    break;
                }
                case /* VR1:unit */ ["u", var id, var x, var y]:
                {
                    var unit = new NativeUnit(Natural(id), Natural(x, 511), Natural(y, 511));
                    if (strict && unit.Id == 0 || !controllable.TryAdd(unit.Id, unit))
                        throw new InvalidDataException("Duplicate controllable unit");
                    break;
                }
                case /* VR1:own */ ["o", var id, var x, var y, var category, var code, var hp, var maxHp, .. var tail]:
                {
                    // Bounded trailing fields, any order: "repair" marks a
                    // repair-mode IFV; "cargo" + count is the visible bale
                    // load of an own harvester (both engines emit it).
                    string? mode = null;
                    int? cargo = null, occupants = null, capacity = null, veterancy = null, passengerSizeUsed = null;
                    string? mission = null;
                    bool? moving = null, reloading = null;
                    int? dx = null, dy = null, ammo = null, maxAmmo = null;
                    NativeCombat? combat = null;
                    List<int>? riders = null;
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
                        else if (tail[i] == "transport" && vera && sdk == 6 && transportCargo && capacity is null &&
                                 category is "vehicle" or "naval" or "aircraft" && i + 3 < tail.Length &&
                                 Count(tail[i + 1]) is { } passengers && Count(tail[i + 2]) is { } slots && slots > 0 &&
                                 Count(tail[i + 3]) is { } used && passengers <= slots && used <= slots &&
                                 (passengers != 0 || used == 0))
                        {
                            (occupants, capacity) = (passengers, slots);
                            // VIEW1-5 already encode the common one-slot-per-passenger case.
                            if (used != passengers) passengerSizeUsed = used;
                            i += 3;
                        }
                        else if (tail[i] == "state" && vera && sdk == 6 && unitState && category != "building" &&
                                 mission is null && i + 7 < tail.Length && TypeToken(tail[i + 1]))
                        {
                            mission = tail[++i];
                            moving = StateFlag(tail[++i]);
                            dx = OptionalNumber(tail[++i], 511);
                            dy = OptionalNumber(tail[++i], 511);
                            ammo = OptionalNumber(tail[++i], int.MaxValue);
                            maxAmmo = OptionalNumber(tail[++i], int.MaxValue);
                            reloading = StateFlag(tail[++i]);
                            if ((dx is null) != (dy is null) || (ammo is null) != (maxAmmo is null) ||
                                (ammo is null) != (reloading is null) || maxAmmo == 0 ||
                                reloading == true && ammo >= maxAmmo)
                                throw new InvalidDataException("Inconsistent own unit state");
                        }
                        else if (tail[i] == "rider" && mission is not null && occupants > 0 && i + 1 < tail.Length)
                        {
                            int rider = Natural(tail[++i]);
                            riders ??= [];
                            if (rider == 0 || rider == Natural(id) || riders.Count >= occupants || riders.Contains(rider))
                                throw new InvalidDataException("Invalid passenger manifest");
                            riders.Add(rider);
                        }
                        else if (tail[i] == "cargo" && cargo is null && category is "vehicle" or "naval" &&
                                 i + 1 < tail.Length && int.TryParse(tail[i + 1], NumberStyles.None,
                                     CultureInfo.InvariantCulture, out int load) && load is >= 0 and <= 999)
                        {
                            cargo = load;
                            i++;
                        }
                        else if (tail[i] == "combat" && vera && observations && combat is null && i + 7 < tail.Length)
                        {
                            combat = new(Natural(tail[++i], 255), Natural(tail[++i], 255), OptionalNumber(tail[++i], 255),
                                Integer(tail[++i]), Natural(tail[++i]), OptionalNumber(tail[++i], 511), OptionalNumber(tail[++i], 511));
                            if (combat.X.HasValue != combat.Y.HasValue || combat.Object != 0 && combat.X.HasValue)
                                throw new InvalidDataException("Ambiguous combat target");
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
                        category, code, Natural(hp), Natural(maxHp), mode, cargo, occupants, capacity, veterancy, passengerSizeUsed,
                        mission, moving, dx, dy, ammo, maxAmmo, reloading,
                        mission is not null && occupants.HasValue ? riders?.ToArray() ?? [] : null, combat);
                    if (unit.Hp <= 0 || unit.MaxHp <= 0 || strict && unit.Id == 0 || !detailed.TryAdd(unit.Id, unit))
                        throw new InvalidDataException("Invalid or duplicate friendly object");
                    break;
                }
                case /* VR1:economy */ ["p", var credits, var output, var drain] when economy is null:
                    economy = new(Integer(credits), Integer(output), Integer(drain));
                    break;
                case /* VR1:terrain */ ["t", var x, var y, var kind, .. var extra]:
                {
                    // Optional marks, fixed order: gems, object NAME, overlay NAME.
                    int at = 0;
                    bool? gems = null;
                    string? obj = null, overlay = null;
                    if (at < extra.Length && extra[at] == "gems" && gemRows && kind == "5") { gems = true; at++; }
                    if ((yr6 || mapObjects && vera) && at + 1 < extra.Length && extra[at] == "object" && TypeToken(extra[at + 1])) { obj = extra[at + 1]; at += 2; }
                    if ((yr6 || mapObjects && vera) && at + 1 < extra.Length && extra[at] == "overlay" && TypeToken(extra[at + 1])) { overlay = extra[at + 1]; at += 2; }
                    var cell = new TerrainCell(Natural(x, 511), Natural(y, 511), Natural(kind, 11), gems, obj, overlay);
                    if (vera && observations && terrainIntel && at + 1 < extra.Length && extra[at] is "site" or "sparse")
                    {
                        bool sparse = extra[at] == "sparse";
                        int bits = Natural(extra[at+1], (1 << 26) - 1);
                        if ((bits & (1 << 18)) != 0 || (sparse && (at != 0 || extra.Length != 2)))
                            throw new InvalidDataException("Invalid site flags");
                        cell = cell with { SiteFlags = bits | (sparse ? 1 << 26 : 0) };
                        at += 2;
                    }
                    if (vera && observations && extra.Length - at is 6 or 19 && extra[at] == "ground")
                    {
                        cell = cell with
                        {
                            Height = Natural(extra[at+1], 255), BridgeDeck = Natural(extra[at+2], 2),
                            Obstructed = Natural(extra[at+3], 1) != 0, Passable = Natural(extra[at+4], 255),
                            Ore = OptionalNumber(extra[at+5], int.MaxValue),
                            Zones = extra.Length - at == 19 ? extra[(at+6)..].Select(Integer).ToArray() : null
                        };
                        at = extra.Length;
                    }
                    if (at != extra.Length) throw new InvalidDataException("Unknown or malformed native snapshot field");
                    if (mirror is not null) mirror.Set(cell);
                    else if (!land.TryAdd((cell.X, cell.Y), cell))
                        throw new InvalidDataException("Duplicate terrain cell");
                    break;
                }
                case /* VR1:survey */ ["D", var status] when vera && observations && terrainIntel && survey is null:
                    survey = Natural(status, 7);
                    break;
                case /* VR1:remove */ ["r", var x, var y] when mirror is not null:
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
                case /* VR1:production */ ["q", var category, var code, var progress, var state, var queued]:
                {
                    if (!BotProtocol.ProductionCategory(category) || !TypeToken(code)
                        || state is not ("building" or "paused" or "ready" or "queued"))
                        throw new InvalidDataException("Invalid production queue record");
                    int pct = Natural(progress, 100), count = Natural(queued, 8192);
                    if (!productionKeys.Add((category, code)) ||
                        (state == "ready" && pct != 100) || (state == "queued" && (pct != 0 || count == 0)))
                        throw new InvalidDataException("Invalid queue state or duplicate production record");
                    production.Add(new(category, code, pct, state, count));
                    break;
                }
                case /* VR1:ally */ ["L", var id, var x, var y, var category, var code, var hp, var owner, var rank, var mode, var cargo, var occupants, var capacity] when vera:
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
                case /* VR1:explored */ ["M"] when vera && explored is null:
                    explored = new();
                    break;
                case /* VR1:span */ ["m", var y, var x, var cells] when vera && explored is not null:
                {
                    var mapRow = new ExploredRow(Natural(y, 511), Natural(x, 511), cells);
                    if (cells.Length == 0 || cells.Length > 512 - mapRow.X ||
                        cells.Any(ch => ch is not (>= '0' and <= '9' or 'a' or 'b' or 'f' or >= 'g' and <= 'r')) ||
                        !explored.TryAdd(mapRow.Y, mapRow))
                        throw new InvalidDataException("Invalid explored map row");
                    break;
                }
                case /* VR1:enemy */ ["e" or "n", var id, var x, var y, var category, var code, var health, .. var more]:
                {
                    bool isNeutral = fields[0] == /* tag:neutral */ "n";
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
                case /* VR1:player */ ["P", var pName, var pCountry, var pKind, var pState, var pOwn] when vera:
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
                case /* VR1:sites */ ["I", var rowSites] when vera && sdk == 6 && observations && placeable:
                    sites.Add(PlacementSites.Parse(rowSites, production, orders, sites));
                    break;
                case /* VR1:action */ ["a", ..]:
                {
                    var order = ParseOrder(fields, vera, sdk);
                    if (uniqueOrders.Add(order)) orders.Add(order);
                    else if (strict) throw new InvalidDataException("Duplicate native action");
                    break;
                }
                case /* VR1:capabilities */ ["c", var id, var raw] when sdk == 6:
                {
                    string[] kinds = raw.Split(',');
                    if (!ValidCapabilityRow(kinds) || (!vera || !terrainIntel) && kinds.Any(k => k is "fire_ground" or "turret_fire") ||
                        !unitState && kinds.Contains("board") || capabilities.Count >= Vr1Limits.Own ||
                        !capabilities.TryAdd(Natural(id), kinds))
                        throw new InvalidDataException("Invalid parameterized action capability");
                    break;
                }
                case /* VR1:request */ ["w", var code, "cell" or "none"] when sdk == 6:
                    if (!TypeToken(code) || code.Contains(':') || superweapons.Count >= 128 ||
                        !superweapons.TryAdd(code, new(code, fields[2])))
                        throw new InvalidDataException("Invalid superweapon capability");
                    break;
                case /* VR1:projectile */ ["J", var px, var py, var pz] when vera && sdk == 6:
                    if ((projectiles ??= []).Count >= 8192) throw new InvalidDataException("Projectile row limit");
                    projectiles.Add(new(Natural(px, 131071), Natural(py, 131071), Integer(pz)));
                    break;
                case /* VR1:publicTimer */ ["S", var house, var sw, var seconds] when vera && sdk == 6:
                    if (!TypeToken(sw) || (publicTimers ??= []).Count >= 1024 ||
                        !players.Any(p => p.Name == house && !p.Own))
                        throw new InvalidDataException("Invalid public timer");
                    publicTimers.Add(new(house, sw, Natural(seconds)));
                    break;
                case /* VR1:timer */ ["W", var timerCode, "charging" or "paused" or "ready" or "idle" or "draining", var frames]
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
        if (identity && !complete && (jobs is not null || changes is not null || detailed.Values.Any(u => u.Category == "building" && u.Riders is not null)))
            throw new InvalidDataException("Incomplete identity batch");
        if (unitState || identity)
        {
            var aboard = new HashSet<int>();
            foreach (var carrier in detailed.Values)
                if (carrier.Riders is { } ids && ids.Any(id => id == 0 || detailed.ContainsKey(id) || enemy.ContainsKey(id) ||
                    neutral.ContainsKey(id) || allies.ContainsKey(id) || !aboard.Add(id)))
                    throw new InvalidDataException("Conflicting passenger identity");
        }
        // Terminal views carry no rows, so the mirror only stands in for playing views.
        if (mirror is not null && phase == Phase.Playing) land = mirror.Cells();
        int[]? obstacles = null;
        if (survey.HasValue || land.Values.Any(t => t.SiteFlags.HasValue))
        {
            if (survey is null or 2 or 6 || land.Values.Any(t => t.SiteFlags is null))
                throw new InvalidDataException("Incomplete survey");
            var extraCells = new List<int>();
            foreach (var t in land.Values.ToArray())
            {
                if (explored is not null && (!explored.TryGetValue(t.Y, out var span) ||
                    t.X < span.X || t.X - span.X >= span.Cells.Length ||
                    span.Cells[t.X - span.X] is < 'g' or > 'r'))
                    throw new InvalidDataException("Survey outside current sight");
                if ((t.SiteFlags!.Value & (1 << 26)) == 0)
                {
                    if (t.Passable is null) throw new InvalidDataException("Missing survey ground");
                    continue;
                }
                if ((survey & 1) == 0 || extraCells.Count >= 8192 || (t.SiteFlags.Value & 0x20c00) == 0)
                    throw new InvalidDataException("Unexpected sparse obstacle");
                land.Remove((t.X, t.Y));
                extraCells.Add(t.Y * 512 + t.X);
                extraCells.Add(t.SiteFlags.Value & ((1 << 26) - 1));
            }
            if (extraCells.Count > 0) obstacles = extraCells.ToArray();
        }
        if (controllable.Count > Vr1Limits.Own || detailed.Count > Vr1Limits.Own || orders.Count > 4096
            || land.Count > Vr1Limits.Terrain
            || enemy.Count + neutral.Count > Vr1Limits.Contact || allies.Count > Vr1Limits.Ally || production.Count > Vr1Limits.Production)
            throw new InvalidDataException("Native observation exceeds bounds");
        if (vera && (orders.Count > Vr1Limits.Order || orders.Count(o => BotProtocol.IsObjectCandidate(o.Kind)) > Vr1Limits.Target ||
                     orders.Count(o => o.Kind is "board" or "repair_vehicle") > Vr1Limits.Transport ||
                     orders.Count(o => o.Kind == "force_attack") > Vr1Limits.ForceCell ||
                     orders.Count(o => o.Kind == "place") > Vr1Limits.Place))
            throw new InvalidDataException("VERA actions exceed bounds");
        if (yr6 && (orders.Count(o => o.Kind == "detonate") > 128 || orders.Count(o => o.Kind == "sell_wall") > 128 ||
            orders.Count(o => BotProtocol.IsObjectCandidate(o.Kind) && o.Kind != "detonate") > 384 ||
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
            if (kinds.Any(k => BotProtocol.BuildingParameter(k) ? !OwnBuilding(actor) : !controllable.ContainsKey(actor)))
                throw new InvalidDataException("Unauthorized capability actor");
        foreach (var order in orders)
        {
            int actor = order.Subject, target = order.Arg1;
            bool infantry = controllable.ContainsKey(actor) && detailed[actor].Category == "infantry";
            // A VR1 static gun receives only host-validated fire candidates.
            // It never joins the controllable (mobile) set. Preserve YR1.
            bool staticFire = vera && sdk == 6 && OwnBuilding(actor);
            bool enemyShot = enemy.ContainsKey(target) && (controllable.ContainsKey(actor) ||
                staticFire && TargetSight(target));
            bool allowed = BotProtocol.GuardFor(order.Kind) switch
            {
                CandidateGuard.OwnHouse => vera && sdk == 6,
                CandidateGuard.Mobile => controllable.ContainsKey(actor),
                CandidateGuard.FireEnemy => enemyShot,
                CandidateGuard.MobileSample => controllable.ContainsKey(actor) &&
                    (!vera && order.Kind == "harvest" || land.ContainsKey((order.Arg1, order.Arg2))),
                CandidateGuard.FireSample => (controllable.ContainsKey(actor) || staticFire) &&
                    land.ContainsKey((order.Arg1, order.Arg2)),
                CandidateGuard.FireVisible => enemyShot || controllable.ContainsKey(actor) && actor != target &&
                    (neutral.ContainsKey(target) || OwnBuilding(target) || controllable.ContainsKey(target)),
                CandidateGuard.InfantryCapture => infantry && (EnemyBuilding(target) || neutral.ContainsKey(target)),
                CandidateGuard.InfantryRepair => infantry && OwnBuilding(target) &&
                    (!vera || detailed[target].Hp < detailed[target].MaxHp),
                CandidateGuard.MobileTransport => actor != target && controllable.ContainsKey(actor) && controllable.ContainsKey(target)
                    && detailed[target].Category is "vehicle" or "naval" or "aircraft",
                CandidateGuard.Transport => sdk == 6 && OwnBuilding(actor) || controllable.ContainsKey(actor) && detailed[actor].Category is "vehicle" or "naval" or "aircraft",
                CandidateGuard.Sample => land.ContainsKey((order.Arg1, order.Arg2)),
                CandidateGuard.Visible => TargetSight(target),
                CandidateGuard.RepairDamagedVehicle => actor != target && controllable.ContainsKey(actor)
                    && detailed[actor].Mode == "repair" && detailed.TryGetValue(target, out var damaged)
                    && damaged.Category is "vehicle" or "naval" && damaged.Hp < damaged.MaxHp,
                CandidateGuard.InfantryEnemyBuilding => infantry && EnemyBuilding(target),
                CandidateGuard.InfantryEnemyInfantry => infantry && enemy.TryGetValue(target, out var inf) && inf.Category == "infantry",
                CandidateGuard.DamagedBuilding when vera => OwnBuilding(actor) && detailed[actor].Hp < detailed[actor].MaxHp,
                CandidateGuard.DamagedBuilding or CandidateGuard.OwnBuilding => OwnBuilding(actor),
                CandidateGuard.QueueReady => production.Any(q => q.State == "ready" && q.Type == order.Type &&
                                                q.Category == order.Category),
                CandidateGuard.QueueActive when vera => production.Any(q => q.Type == order.Type && q.Category == order.Category && q.State is "building" or "paused"),
                CandidateGuard.QueuePaused when vera => production.Any(q => q.Type == order.Type && q.Category == order.Category && q.State == "paused"),
                CandidateGuard.QueuePresent when vera => productionKeys.Contains((order.Category!, order.Type!)),
                CandidateGuard.Offer or CandidateGuard.QueueActive or CandidateGuard.QueuePaused or
                    CandidateGuard.QueuePresent => true,
                _ => false,
            };
            if (!allowed || strict && BotProtocol.IsObjectCandidate(order.Kind) && !TargetSight(target))
                throw new InvalidDataException("Unauthorized native action reference");
        }
        orders.RemoveAll(o => BotProtocol.IsObjectCandidate(o.Kind) && !detailed.ContainsKey(o.Arg1) && !provedIds.Contains(o.Arg1));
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
                     superweaponTimers.Count == 0 ? null : superweaponTimers.Values.ToArray(), publicTimers?.ToArray(), projectiles?.ToArray(),
                     sites.Count == 0 ? null : sites.ToArray(), survey, obstacles, identity, complete ? changes?.ToArray() ?? [] : null,
                     complete ? jobs?.Values.ToArray() ?? [] : null);
    }

    private static string[] Fields(string row) => row.TrimEnd('\r').Split('\t');

    private static bool ObjectCategory(string value) => value is "infantry" or "vehicle" or "building" or "aircraft" or "naval";
    /// House names are bounded ASCII tokens (spaces and percent escapes allowed).
    private static bool HouseName(string value) =>
        value.Length is >= 1 and <= 128 && value.All(c => c is >= ' ' and <= '~');
    private static bool TypeToken(string value) => value.Length is >= 1 and <= 23 &&
        value.All(c => c is >= '!' and <= '~');
    // VR1 v6 limits one c row independently of the global action vocabulary.
    internal static bool ValidCapabilityRow(string[] kinds) =>
        kinds.Length is > 0 and <= BotProtocol.CapabilitiesPerActor && kinds.All(k => ParameterShape(k) is not null) &&
        kinds.Distinct().Count() == kinds.Length;

    internal static string? ParameterShape(string kind) => BotProtocol.ParameterShape(kind);

    internal static BotAction? ResolveRequest(BotView view, string token) => BotProtocol.ResolveRequest(view, token);

    private static NativeOrder ParseOrder(string[] fields, bool vera, int sdk)
    {
        if (fields.Length is < 5 or > 7)
            throw new InvalidDataException("Invalid native action length");
        string kind = fields[1];
        string? type = fields.Length >= 6 ? fields[5] : null;
        string? category = fields.Length == 7 ? fields[6] : null;
        int subject = Natural(fields[2]), a = Natural(fields[3]), b = Natural(fields[4]);
        if (type is not null && !TypeToken(type) ||
            category is not null && !BotProtocol.ProductionCategory(category))
            throw new InvalidDataException("Invalid native action metadata");
        if (vera)
        {
            bool valid = BotProtocol.ValidCandidate(kind, subject, a, b, category, fields.Length, sdk);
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
        if ((kind != "detonate" && BotProtocol.IsObjectCandidate(kind) && a > 0 && b == 0 && fields.Length == 5 &&
                (sdk != 6 || subject > 0 && subject != a)) ||
            (kind is "deploy" or "unload" or "repair" or "sell") && a == 0 && b == 0 &&
                (sdk != 6 || subject > 0 && fields.Length is 5 or 7))
            return new(kind, subject, a, b, type, category);
        throw new InvalidDataException("Unknown or malformed native action");
    }

    private static bool? StateFlag(string value) => value switch
    {
        "-1" => null, "0" => false, "1" => true,
        _ => throw new InvalidDataException("Invalid own unit state flag")
    };

    private static int? OptionalNumber(string value, int max) => value == "-1" ? null : Natural(value, max);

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

    // Keep native zone IDs private. Never join two samples through an unseen gap.
    // The delta mirror retains the original labels across decisions.
    internal static TerrainCell[] VisibleZones(TerrainCell[] cells)
    {
        if (!cells.Any(c => c.Zones is not null)) return cells;
        var index = new Dictionary<(int, int), int>(cells.Length);
        var visible = (TerrainCell[])cells.Clone();
        for (int i = 0; i < cells.Length; i++)
        {
            if (cells[i].Zones is null) continue;
            index.Add((cells[i].X, cells[i].Y), i);
            visible[i] = cells[i] with { Zones = new int[13] };
        }
        // The eight neighbours are the same for all movement types.
        var adjacent = new int[cells.Length * 8];
        var degree = new byte[cells.Length];
        foreach (int i in index.Values)
        {
            var c = cells[i];
            for (int y = c.Y - 1; y <= c.Y + 1; y++)
            for (int x = c.X - 1; x <= c.X + 1; x++)
                if (index.TryGetValue((x, y), out int j) && j != i &&
                    (c.SiteFlags is null || c.Height == cells[j].Height ||
                     Math.Abs(c.Height.GetValueOrDefault() - cells[j].Height.GetValueOrDefault()) == 1 &&
                     ((c.SiteFlags | cells[j].SiteFlags) & 255) != 0))
                    adjacent[8 * i + degree[i]++] = j;
        }
        var pending = new Queue<int>();
        for (int k = 0; k < 13; k++)
        {
            int label = 0;
            foreach (int start in index.Values)
            {
                int zone = cells[start].Zones![k];
                // VERA's raw movement rows reserve 0, 1 and the invalid word.
                if (zone is <= 1 or 65535) { visible[start].Zones![k] = -1; continue; }
                if (visible[start].Zones![k] != 0) continue;
                visible[start].Zones![k] = ++label;
                pending.Enqueue(start);
                while (pending.TryDequeue(out int i))
                {
                    foreach (int j in adjacent.AsSpan(i * 8, degree[i]))
                        if (visible[j].Zones![k] == 0 && cells[j].Zones![k] == zone)
                        {
                            visible[j].Zones![k] = label;
                            pending.Enqueue(j);
                        }
                }
            }
        }
        return visible;
    }

    // Join only already disclosed mobile anchors. Never read raw occupation
    // bits. Components stop at missing samples and never consult a far ramp.
    internal static TerrainCell[] SurveyCells(TerrainCell[] cells, IEnumerable<BotUnit> contacts)
    {
        var occupied = contacts.Where(u => u.Category is "vehicle" or "infantry" or "naval")
            .Select(u => (u.X, u.Y)).ToHashSet();
        var result = (TerrainCell[])cells.Clone();
        var decks = new Dictionary<(int, int), int>();
        for (int i = 0; i < cells.Length; i++)
        {
            var c = cells[i];
            if (c.SiteFlags is not int flags) continue;
            if (occupied.Contains((c.X, c.Y))) flags |= 1 << 18;
            result[i] = c with { SiteFlags = flags };
            if (c.BridgeDeck > 0 && (flags & (1 << 20)) != 0) decks.Add((c.X, c.Y), i);
        }
        int label = 0;
        var queue = new Queue<int>();
        foreach (int start in decks.Values)
        {
            if (result[start].DeckZone.HasValue) continue;
            result[start] = result[start] with { DeckZone = ++label };
            queue.Enqueue(start);
            while (queue.TryDequeue(out int i))
            {
                var c = result[i];
                foreach (var pos in new[] { (c.X-1,c.Y), (c.X+1,c.Y), (c.X,c.Y-1), (c.X,c.Y+1) })
                    if (decks.TryGetValue(pos, out int j) && result[j].DeckZone is null)
                    {
                        result[j] = result[j] with { DeckZone = label };
                        queue.Enqueue(j);
                    }
            }
        }
        return result;
    }

    public BotView Filter(int tick, int[] rally, Dictionary<int, string> seatAliases, EnemyAliases? enemyAliases = null,
        int maxOrdersPerStep = 1, IdentityHistory? history = null)
    {
        if (Phase != Phase.Playing)
            throw new InvalidOperationException("Cannot export a non-playing view to a bot");
        var unitViews = new List<BotUnit>();
        var buildingViews = new List<BotUnit>();
        var ownById = new Dictionary<int, BotUnit>();
        string OwnAlias(int id)
        {
            if (!seatAliases.TryGetValue(id, out string? alias))
                seatAliases[id] = alias = $"u{seatAliases.Count + 1}";
            return alias;
        }
        enemyAliases ??= new();
        enemyAliases.Refresh(Enemies, NeutralBuildings, Allies);
        var active = Units.Select(u => u.Id).ToHashSet();
        foreach (var unit in Units)
        {
            string alias = OwnAlias(unit.Id);
            // The stock client gives a health bar, not the exact hit-point counter.
            int? health = unit.Hp is { } hp && unit.MaxHp is { } max
                ? (int)Math.Clamp(((long)hp * 20 + max / 2) / max, hp > 0 ? 1 : 0, 20) * 5
                : null;
            var obj = new BotUnit(alias, unit.X, unit.Y, unit.Category, unit.Code, health, unit.Mode,
                Capabilities?.GetValueOrDefault(unit.Id), unit.Cargo, unit.Occupants, unit.Capacity,
                Veterancy: unit.Veterancy, PassengerSizeUsed: unit.PassengerSizeUsed,
                Mission: unit.Mission, Moving: unit.Moving, DestinationX: unit.DestinationX, DestinationY: unit.DestinationY,
                Ammo: unit.Ammo, MaxAmmo: unit.MaxAmmo, Reloading: unit.Reloading,
                Passengers: unit.Category == "building" ? null : unit.Riders?.Select(OwnAlias).ToArray());
            if (unit.Combat is { } c)
            {
                var target = c.Object == 0 ? null : active.Contains(c.Object) ? OwnAlias(c.Object) : enemyAliases.VisibleAlias(c.Object);
                bool known = target is not null || c.X is not null;
                obj = obj with
                {
                    WeaponReady = c.Has(1), Online = unit.Category == "building" ? c.Has(2) : null,
                    UnderConstruction = c.Has(4), Deployed = c.Has(8), Cloaked = c.Has(16), Parasite = c.Has(32),
                    Target = target, TargetX = c.X, TargetY = c.Y, TargetInRange = known && c.Has(64),
                    CanFireAtTarget = known && c.Has(128), Facing = c.Facing, TurretFacing = c.Turret,
                    ExperienceBits = c.Bits, Experience = (int)(BitConverter.Int32BitsToSingle(c.Bits) * 100d)
                };
            }
            ownById.Add(unit.Id, obj);
            (unit.Category == "building" ? buildingViews : unitViews).Add(obj);
        }
        // Allocate optional member aliases after the baseline snapshot, even when a
        // member has never appeared on the map. They are never action subjects.
        if (IdentityEnabled)
        {
            int index = 0;
            foreach (var b in Units.Where(u => u.Category == "building"))
            {
                if (b.Occupants == 0 || b.Riders is not null)
                    buildingViews[index] = buildingViews[index] with { Passengers = b.Riders?.Select(OwnAlias).ToArray() ?? [] };
                index++;
            }
        }
        BotUnit ProjectContact(NativeEnemy e) => new(enemyAliases[e.Id], e.X, e.Y, e.Category, e.Type, Math.Max(5, e.Health), Mode: e.Mode, Cargo: e.Cargo, Occupants: e.Occupants,
            Capacity: e.Capacity, Owner: e.Owner, Veterancy: e.Veterancy);
        var visible = Enemies.Select(ProjectContact).ToArray();
        var neutral = NeutralBuildings.Select(ProjectContact).ToArray();
        var contacts = Enemies.Concat(NeutralBuildings).ToDictionary(e => e.Id, ProjectContact);
        BotAction[] actions = [new("wait", "wait"), .. Orders.Select(Project)];
        var allies = Allies?.Select(ProjectContact).ToArray();
        var terrain = VisibleZones(Terrain);
        if (Survey.HasValue)
            terrain = SurveyCells(terrain, unitViews.Concat(visible).Concat(allies ?? []));
        return new(tick, Frame, rally, unitViews.ToArray(), Economy, buildingViews.ToArray(),
                     terrain, visible, actions, Production, neutral, SdkVersion == 6 ? maxOrdersPerStep : 1, Superweapons,
                     Players?.Select(p => new BotPlayer(p.Name, p.Country, p.Human, p.Defeated, p.Own)).ToArray(),
                     allies, ExploredTerrain, SuperweaponTimers, null, EnemySuperweaponTimers, EnemyProjectiles, Placeable: Placeable, TerrainStatus: Survey, Obstacles: Obstacles,
                     IdentityEvents: history?.Project(this, tick, active, seatAliases),
                     ProductionJobs: Jobs?.Select(j => new ProductionJob($"j{j.Id}", j.Category, j.Type, j.Start, j.State,
                         j.Product == 0 ? [] : [seatAliases[j.Product]])).ToArray());

        BotAction Project(NativeOrder o, int i)
        {
            string id = $"a{tick}_{i}";
            return BotProtocol.ShapeFor(o.Kind) switch
            {
                CandidateShape.Product => new(id, o.Kind, Type: o.Type, Category: o.Category),
                CandidateShape.Placement => new(id, o.Kind, X: o.Arg1, Y: o.Arg2, Type: o.Type, Category: o.Category),
                CandidateShape.House => new(id, o.Kind),
                CandidateShape.WorldCell => new(id, o.Kind, X: o.Arg1, Y: o.Arg2),
                CandidateShape.Object or CandidateShape.WorldTarget => TargetAction(id, o),
                CandidateShape.Self =>
                    new(id, o.Kind, seatAliases[o.Subject],
                         Type: o.Type ?? (SdkVersion >= 5 ? ownById[o.Subject].Type : null),
                         Category: o.Category ?? (SdkVersion >= 5 ? ownById[o.Subject].Category : null)),
                CandidateShape.Cell => new(id, o.Kind, seatAliases[o.Subject], o.Arg1, o.Arg2),
                _ => throw new InvalidDataException("Unknown candidate projection"),
            };
        }
        BotAction TargetAction(string id, NativeOrder order)
        {
            var target = ownById.GetValueOrDefault(order.Arg1) ?? contacts[order.Arg1];
            return new(id, BotProtocol.PublicKind(order.Kind),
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
