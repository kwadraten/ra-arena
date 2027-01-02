using System.Text;
using System.Text.Json;
using static RaArena.CncnetBackend;

namespace RaArena;

internal static class SelfTest
{
    private static NativeView Snapshot() => Parse("""
        YR1	45	playing	0
        u	1054293	10	12
        a	attack_move	1054293	11	12
        p	9800	50	30
        o	1054293	10	12	vehicle	MTNK	94	100
        o	1054299	6	8	building	GAPOWR	900	900
        t	10	12	0
        """ + "\n");

    private static void CheckTerrainBitmap()
    {
        TerrainCell[] cells = [new(9, 10, 5, true, "TREE"), new(11, 11, 2, false, Overlay: "BRIDGE")];
        byte[] expected = [9, 0, 10, 0, 3, 0, 2, 0, 0x21, 0x75, 4, 84, 82, 69, 69,
                           0x92, 6, 66, 82, 73, 68, 71, 69];
        Require(TerrainBitmap.TryEncode(cells)?.SequenceEqual(expected) == true, "terrain grid bitmap wire format");
        Require(TerrainBitmap.TryEncode([])?.SequenceEqual(new byte[8]) == true, "empty terrain grid");
        Require(TerrainBitmap.TryEncode([cells[1], cells[0]]) is null, "unordered terrain stays on JSON");
        var empty = new BotView(1, 16, [9, 10], [], null, [], [], [], [], [], []);
        byte[] payload = [
            0, 0, // string table
            1, 0, 0, 0, 16, 0, 0, 0, 1, 0, 0, 0, 9, 0, 0, 0, 10, 0, 0, 0,
            0, // no economy
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255,
            8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        var frame = BinaryBotView.Encode(empty, new byte[8]).Span;
        Require(frame.StartsWith("VIEW1 51\n"u8) && frame[9..].SequenceEqual(payload), "binary observation framing");
        var observed = empty with
        {
            Units = [new("u1", 9, 10, "infantry", "E1", 100, Capabilities: ["march"])],
            Terrain = cells,
        };
        Require(NativeView.ResolveRequest(observed, "r:1:march:u1:11:11") is { X: 11, Y: 11 } &&
                NativeView.ResolveRequest(observed, "r:1:march:u1:10:10") is null,
                "strategic movement respects the observed terrain mask");
        var ranked = observed with { Units = [observed.Units[0] with { Veterancy = 3 }] };
        var legacy = BinaryBotView.Encode(ranked, expected);
        var withVeterancy = BinaryBotView.Encode(ranked, expected, veterancy: true);
        Require(legacy.Span.StartsWith("VIEW1 "u8) && withVeterancy.Span.StartsWith("VIEW2 "u8) &&
                withVeterancy.Length == legacy.Length + sizeof(int), "veterancy is confined to the negotiated layout");
        const string teamView = "VR1\t16\tplaying\t0\nv\t6\n" +
            "P\thome\tAmericans\thuman\talive\town\nP\tally\tFrench\thuman\talive\tother\n" +
            "u\t1\t10\t10\no\t1\t10\t10\tvehicle\tMTNK\t100\t100\n" +
            "c\t1\tmarch\nt\t10\t10\t0\nt\t11\t10\t0\n" +
            "L\t2\t11\t10\tvehicle\tFV\t75\tally\t3\trepair\t-1\t-1\t-1\n" +
            "M\nm\t10\t10\tggf2\n";
        var team = NativeView.ParseVera(teamView).Filter(1, [9, 10], new());
        Require(team.Allies?.Single() is { Id: "l1", Owner: "ally", Veterancy: 3, Mode: "repair", Capabilities: null } &&
                team.Enemies.Length == 0 && team.Units.Length == 1 &&
                team.ExploredTerrain?.Single().Cells == "ggf2" && team.Terrain.Length == 2,
                "allied observation and explored map do not turn into actors or live terrain");
        Require(NativeView.ResolveRequest(team, "r:1:march:u1:13:10") is { X: 13 } &&
                NativeView.ResolveRequest(team, "r:1:march:u1:12:10") is { X: 12 } &&
                NativeView.ResolveRequest(team, "r:1:march:l1:13:10") is null,
                "exploration movement accepts a fog or shroud cell while allies remain read-only");
        Require(BinaryBotView.Encode(team, new byte[8], mapKnowledge: true).Span.StartsWith("VIEW3 "u8),
                "map knowledge uses its negotiated binary layout");
    }

    public static async Task RunAsync()
    {
        CheckMatchLimits();
        CheckLinuxCgroupSupport();
        CheckMapCatalog();
        CheckOnlineSpawn();
        CheckTerrainBitmap();
        await ProtocolTest.RunAsync(Require);
        CppBotArtifactTest.Run();
        var view = Snapshot();
        var bot = view.Filter(8, [20, 23], new());
        Require(bot.Units.Single().Id == "u1" && bot.Units[0].Type == "MTNK" &&
                bot.Units[0].Health == 95, "friendly unit projection and health bar quantization");
        Require(bot.Buildings.Single().Type == "GAPOWR", "friendly building projection");
        Require(bot.Economy?.Credits == 9800 && bot.Terrain.Length == 1 && bot.Enemies.Length == 0,
                "economy, visible terrain and no unproven enemy data");
        Require(bot.Actions.Length == 2 && bot.Actions[1] == new BotAction("a8_0", "attack_move", "u1", 11, 12),
                "owned native order projection");
        Require(!JsonSerializer.Serialize(bot, Program.Json).Contains("1054293", StringComparison.Ordinal),
                "raw object ID must not reach the bot");
        Reject("YR1\t4\tplaying\t0\na\tmove\t2\t1\t2\n");
        Reject("YR1\t4\tplaying\t0\nenemy\t2\t1\t2\n");
        Reject("YR1\t4\tplaying\t0\nt\t1\t2\t12\n");
        Reject("YR1\t4\twin\t0\nu\t1\t1\t1\n");
        Reject("YR1\t4\tplaying\t0\nu\t1\t1\t1\nu\t1\t2\t1\n");
        Reject("YR1\t4\tplaying\t0\np\t1\t1\t1\np\t1\t1\t1\n");
        Reject("YR1\t4\tplaying\t0\nv\t2\nu\t1\t1\t1\na\tattack\t1\t700\t0\n");
        Reject("YR1\t4\tplaying\t0\nv\t2\na\tplace\t42\t1\t2\tGAPOWR\tbuilding\n");
        Reject("YR1\t4\tplaying\t0\nv\t2\na\tproduce\t7\t8\t1\tGAPOWR\n");
        Reject("YR1\t4\tplaying\t0\nv\t2\nq\tdefense\tGAPILL\t99\tready\t0\n");
        Reject("YR1\t4\tplaying\t0\nv\t2\nq\tnaval\tDLPH\t0\tqueued\t0\n");
        const string vera = "VR1\t45\tplaying\t0\nv\t6\nu\t1\t10\t12\no\t1\t10\t12\tvehicle\tMTNK\t94\t100\n";
        const string index = "q\tbuilding\tPWR\t100\tready\t0\nI\tPWR:building:0080300804\n";
        var controls = NativeView.ParseVera(vera + "o\t5\t13\t12\tbuilding\tGAPILE\t60\t100\n" +
            "a\tstop_repair\t5\t0\t0\na\tsurrender\t0\t0\t0\n").Filter(8, [10, 10], new());
        Require(controls.Actions.Single(a => a.Kind == "stop_repair") is { Type: "GAPILE", Unit: not null } &&
                controls.Actions.Single(a => a.Kind == "surrender") is { Unit: null, Target: null },
                "stop repair names an owned building and surrender has no target");
        RejectVera(vera + "a\tsurrender\t1\t0\t0\n", false);
        RejectVera(vera + "a\tstop_repair\t1\t0\t0\n", false);
        var indexed = NativeView.ParseVera(vera + index, observations: true, placeable: true).Filter(8, [10, 10], new());
        Require(NativeView.ResolveRequest(indexed, "r:8:place:PWR:4:4") is { Kind: "place", Category: "building", X: 4, Y: 4 } &&
                NativeView.ResolveRequest(indexed, "r:8:place:PWR:5:4") is null &&
                NativeView.ResolveRequest(indexed, "r:7:place:PWR:4:4") is null &&
                NativeView.ResolveRequest(indexed, "r:8:place:OTHER:4:4") is null, "placement index is type, cell and tick scoped");
        var preview = NativeView.ParseVera(vera + index.Replace("ready", "building"), observations: true, placeable: true)
            .Filter(8, [10, 10], new());
        Require(preview.Placeable?.Length == 1 && NativeView.ResolveRequest(preview, "r:8:place:PWR:4:4") is null,
                "preview cannot authorize an unfinished building");
        RejectVera(vera + index, false);
        var oversized = indexed with {
            Placeable = [new("PWR", "building", Enumerable.Range(1, 220000).ToArray())],
            Terrain = [new TerrainCell(1, 1, 1, Passable: 1, Zones: [1])]
        };
        int placementCapacity = 4096;
        var limited = BotSession.EncodeObservation(oversized, null, ref placementCapacity, out var delivered);
        Require(limited.Length <= BotProtocol.ObservationBytes + 1 && delivered.Placeable is null &&
                ReferenceEquals(delivered.Terrain, oversized.Terrain) &&
                NativeView.ResolveRequest(delivered, "r:8:place:PWR:4:4") is null,
                "discard optional placement data before tactical terrain and reject undisclosed cells");
        try
        {
            NativeView.ParseVera(vera + index.Replace("00804", "00803"), observations: true, placeable: true);
            throw new InvalidOperationException("Duplicate placement accepted");
        }
        catch (InvalidDataException) { }
        OrderResult[] feedback = [new(2, 0, "refused", "unknown_action"), new(2, 1, "submitted"),
            new(2, 2, "submitted"), new(2, 3, "submitted"), new(2, 4, "submitted")];
        OrderResult[] masked = [new(5, 0, "submitted"), new(5, 1, "submitted"), new(5, 2, "submitted")];
        BotSession.ApplyReceipt(masked, "s1s", "-C-");
        Require(masked[0] is { Status:"submitted", Event:null, Reason:null } &&
            masked[1] is { Status:"admitted", Event:"Commanded" } &&
            masked[2] is { Status:"submitted", Event:null, EventReason:null }, "private receiver outcomes stay masked");
        OrderResult[] ignored = [new(5, 0, "submitted")];
        BotSession.ApplyReceipt(ignored, "1", "2");
        Require(ignored[0] is { Event: "OrderRefused", EventReason: "IgnoresOrders" },
            "receiver reports units that ignore orders");
        foreach (var (bits, events) in new[] { ("s", "C"), ("s", "7"), ("0", "C"), ("1", "CC"), ("1", "5") })
        {
            try { BotSession.ApplyReceipt([new(2, 0, "submitted")], bits, events); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Malformed receiver event accepted");
        }
        BotSession.ApplyReceipt(feedback, "11v1", "C7--");
        Require(feedback[0].Event is null && feedback[1].Event == "Commanded" &&
                feedback[2] is { Status: "admitted", Event: "OrderRefused", EventReason: "CannotPlace" } &&
                feedback[3].Reason == "engine_validation" && feedback[4].Event is null,
                "receiver events preserve original order indexes and independent admission");
        var veteran = NativeView.ParseVera(vera.TrimEnd('\n') + "\tveterancy\t3\n")
            .Filter(0, [10, 10], new());
        Require(veteran.Units.Single().Veterancy == 3, "own unit star rank survives the VR1 projection");
        RejectVera(vera.TrimEnd('\n') + "\tveterancy\t2\n", terrainGems: false);
        Require(JsonSerializer.Serialize(Parse(vera).Filter(0, [10, 10], new()), Program.Json) ==
                JsonSerializer.Serialize(NativeView.ParseVera(vera).Filter(0, [10, 10], new()), Program.Json),
                "streamed VR1 and byte snapshots project identically");
        foreach (string malformed in new[] { vera.TrimEnd('\n'), vera.Replace("\n", "\r\n"), vera + "é\n", vera + "\0\n",
                     vera + new string('\t', NativeView.FileCap) + "\n" })
        {
            try { NativeView.ParseVera(malformed); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Streamed VR1 accepted an invalid snapshot");
        }
        // Harvester cargo is a negotiated trailing field: valid loads parse
        // into the unit row, empty loads and malformed tails are rejected or
        // absent, and rows without the column parse exactly as before.
        const string cargoRows = "YR1\t45\tplaying\t0\nv\t4\nu\t1\t10\t12\nu\t2\t10\t13\n" +
            "o\t1\t10\t12\tvehicle\tCMIN\t900\t900\tcargo\t11\n" +
            "o\t2\t10\t13\tvehicle\tFV\t900\t900\tcargo\t2\trepair\n";
        var cargoBot = Parse(cargoRows).Filter(0, [20, 23], new());
        Require(cargoBot.Units.Single(u => u.Type == "CMIN").Cargo == 11 &&
                cargoBot.Units.Single(u => u.Type == "FV") is { Cargo: 2, Mode: "repair" },
                "harvester rows with a cargo column project the load alongside mode");
        Require(cargoRows.Contains("cargo", StringComparison.Ordinal), "fixture carries cargo");
        Reject("YR1\t45\tplaying\t0\nv\t4\nu\t1\t10\t12\no\t1\t10\t12\tvehicle\tCMIN\t900\t900\tcargo\n");
        Reject("YR1\t45\tplaying\t0\nv\t4\nu\t1\t10\t12\no\t1\t10\t12\tvehicle\tCMIN\t900\t900\tcargo\t-1\n");
        Reject("YR1\t45\tplaying\t0\nv\t4\nu\t1\t10\t12\no\t1\t10\t12\tvehicle\tCMIN\t900\t900\tcargo\t1000\n");
        Reject("YR1\t45\tplaying\t0\nv\t2\nu\t1\t10\t12\no\t1\t10\t12\tvehicle\tCMIN\t900\t900\tcargo\t4\n"); // pre-v4 snapshots must not carry cargo
        Reject("YR1\t45\tplaying\t0\nv\t4\nu\t1\t10\t12\no\t1\t10\t12\tvehicle\tMTNK\t900\t900\tcargo\t4\tcargo\t4\n");
        Reject("YR1\t45\tplaying\t0\nv\t4\nu\t1\t10\t12\no\t1\t10\t12\tbuilding\tGAREFN\t900\t900\tcargo\t4\n");
        Reject("YR1\t45\tplaying\t0\nv\t4\nu\t1\t10\t12\no\t1\t10\t12\tvehicle\tMTNK\t900\t900\trepair\n");
        var cargoVera = "VR1\t45\tplaying\t0\nv\t6\nu\t1\t10\t12\no\t1\t10\t12\tvehicle\tCMIN\t900\t900\tcargo\t7\n";
        Require(NativeView.ParseVera(cargoVera).Units.Length == 1, "VERA cargo row parses");
        RejectVera("VR1\t45\tplaying\t0\nv\t6\nu\t1\t10\t12\no\t1\t10\t12\tvehicle\tCMIN\t900\t900\trepair\n", true);

        // Seat roster and contact ownership: the scoreboard and unit colors
        // every human player sees, projected to the same names.
        const string roster =
            "VR1\t45\tplaying\t0\nv\t6\n" +
            "P\tArena1\tAmericans\thuman\talive\town\n" +
            "P\tArabs\tArabs\tai\talive\tother\n" +
            "P\tRussians\tRussians\tai\tdefeated\tother\n" +
            "e\t700\t13\t12\tvehicle\tMTNK\t80\towner\tArabs\nt\t13\t12\t0\n" +
            "n\t801\t11\t12\tbuilding\tCAOILD\t100\towner\tNeutral\nt\t11\t12\t0\n";
        // A static gun has only an 'o' record. A fire offer must never turn
        // the building into a mobile actor or bypass current sight proof.
        string towerView = roster.Replace("MTNK", "MGTK") +
            "o\t2\t12\t10\tbuilding\tNALASR\t400\t400\nt\t14\t12\t0\n";
        const string towerFire = "a\tattack\t2\t700\t0\na\tforce_attack_target\t2\t700\t0\na\tforce_attack\t2\t14\t12\n";
        var battery = NativeView.ParseVera(towerView + towerFire).Filter(3, [10, 10], new());
        Require(battery.Units.Length == 0 && battery.Actions.Length == 4 &&
                battery.Actions.Count(a => a.Unit == battery.Buildings.Single().Id) == 3 &&
                battery.Actions.Count(a => a.Kind == "force_attack") == 2 &&
                battery.Actions.Count(a => a.Target == battery.Enemies.Single().Id) == 2 &&
                battery.Actions.Any(a => a is { Kind: "force_attack", Target: null, X: 14, Y: 12 }),
                "VR1 structure fire preserves public aliases and the ground/target distinction");
        foreach (string invalid in new[]
        {
            "move\t2\t14\t12", "harvest\t2\t14\t12", "capture\t2\t801\t0",
            "force_attack\t2\t14\t13", "force_attack_target\t2\t801\t0",
            "force_attack_target\t2\t2\t0", "force_attack_target\t2\t703\t0",
            "attack\t2\t703\t0", "attack\t99\t700\t0", "attack\t2\t801\t0"
        })
            RejectVera(towerView + "a\t" + invalid + "\n", false);
        RejectVera(towerView.Replace("t\t13\t12\t0\n", "") + towerFire, false);
        var transfers = new EnemyAliases();
        BotView Contact(string raw) => Parse(raw).Filter(3, [10, 10], new(), transfers);
        string transferred = roster.Replace("\towner\tArabs", "\towner\tRussians");
        Require(Contact(roster).Enemies.Single().Id == "e1" &&
                Contact(roster).Enemies.Single().Id == "e1" &&
                Contact(transferred).Enemies.Single() is { Id: "e2", Owner: "Russians" } &&
                Contact(transferred).NeutralBuildings.Single().Id == "n1" &&
                Contact(roster).Enemies.Single().Id == "e3",
            "visible ownership transfers invalidate only the transferred contact");
        var rosterView = Parse(roster).Filter(3, [10, 10], new());
        Require(rosterView.Players is { Length: 3 } &&
                rosterView.Players[0] is { Name: "Arena1", Country: "Americans", Human: true, Defeated: false, Own: true } &&
                rosterView.Players[1] is { Name: "Arabs", Human: false, Defeated: false, Own: false } &&
                rosterView.Players[2] is { Name: "Russians", Defeated: true } &&
                rosterView.Enemies.Single() is { Owner: "Arabs" } &&
                rosterView.NeutralBuildings.Single().Owner == "Neutral",
            "player roster and contact ownership project to the bot view");
        Require(Parse(vera).Filter(0, [10, 10], new()).Players is null,
            "views without a roster keep the legacy projection");
        RejectVera(roster.Replace("P\tArabs\tArabs\tai\talive\tother\n", "P\tArabs\tArabs\tai\talive\town\n"), false); // two own seats
        RejectVera(roster.Replace("P\tArabs\tArabs\tai\talive\tother\n", "P\tArabs\tArabs\tai\talive\talien\n"), false);
        RejectVera(roster.Replace("P\tArabs\tArabs\tai\talive\tother\n", "P\tArena1\tArabs\tai\talive\tother\n"), false); // duplicate seat
        RejectVera(roster.Replace("ai\talive\tother", "robot\talive\tother"), false);
        RejectVera(roster.Replace("\towner\tArabs", "\towner"), false); // dangling owner key
        RejectVera(roster.Replace("\towner\tArabs", "\towner\tArabs\towner\tArabs"), false);
        RejectVera(roster.Replace("\towner\tArabs", "\towner\tUnlisted"), false);
        RejectVera(roster.Replace("\towner\tArabs", "\towner\tArena1"), false);
        RejectVera(roster.Replace("\towner\tArabs", ""), false);
        RejectVera(roster.Replace("t\t13\t12\t0\n", ""), false); // attribution cannot replace visibility proof
        Reject("YR1\t45\tplaying\t0\nv\t4\nP\tArena1\tAmericans\thuman\talive\town\n"); // YR bridge has no roster
        Reject("YR1\t45\tplaying\t0\nv\t4\ne\t700\t13\t12\tvehicle\tMTNK\t80\towner\tArabs\nt\t13\t12\t0\n");

        var other = Parse("YR1\t45\tplaying\t0\nu\t905\t2\t4\n").Filter(8, [20, 23], new());
        Require(other.Units.Single().Id == "u1" && other.Economy is null &&
            other.Buildings.Length == 0 && other.Terrain.Length == 0, "seat aliases and projection isolation");
        Require(Consensus(Phase.Win, Phase.Loss)?.Winner == "p1", "two matching native results");
        Require(Consensus(Phase.Win, null) is null, "no one-sided result");
        Require(Consensus(Phase.Win, Phase.Win)?.Status == "invalid", "conflicting results");
        Require(Tournament.Unverified(new("finished", "p1", "victory", Winners: ["p1", "p2"])) is
                { Status: "invalid", Reason: "Unverified external objective", Winner: null, Winners: null } &&
                Tournament.Unverified(new("invalid", null, "engine failure")).Reason == "engine failure" &&
                Tournament.Unverified(new("timeout", null, "VERA matchSeconds reached")).Reason == "VERA matchSeconds reached" &&
                Tournament.Unverified(Tournament.BotForfeit(["cpu_limit", null])!) is
                { Status: "invalid", Winner: null, Reason: "Bot failed", Faults.Count: 1 },
                "unverified trials keep diagnostic failures without awarding a win");
        Require(Tournament.BotForfeit(["test", null])?.Winner == "p2", "one-sided forfeits");
        Require(Tournament.BotForfeit([null, "test", null], 3) is { Status: "forfeit", Winner: null, Faults.Count: 1 },
            "a forfeit among three seats names no winner");
        CheckMultiSeat();
        CheckMatchInfo();

        const string sdkHeader = "YR1\t46\tplaying\t0\nv\t2\nu\t1\t10\t10\n";
        const string sharing =
            "e\t700\t13\t12\tvehicle\tMTNK\t80\na\tattack\t1\t700\t0\n";
        const string macro =
            "q\tbuilding\tGAPOWR\t100\tready\t0\na\tplace\t42\t9\t9\tGAPOWR\tbuilding\n" +
            "a\tproduce\t40\t4\t1\tDLPH\tnaval\na\tproduce\t3\t2\t0\tBEAG\taircraft\n" +
            "a\tproduce\t16\t0\t0\tE1\tinfantry\na\tdeploy\t1\t0\t0\tAMCV\n" +
            "q\tdefense\tGAPILL\t100\tready\t0\na\tplace\t66\t4\t5\tGAPILL\tdefense\n" +
            "q\tvehicle\tMTNK\t10\tpaused\t2\na\tresume\t40\t9\t0\tMTNK\tvehicle\n" +
            "q\tnaval\tDLPH\t0\tqueued\t1\na\tcancel\t40\t4\t1\tDLPH\tnaval\n";
        var aliases = new EnemyAliases();
        var sdk = Parse(sdkHeader + sharing + macro + "t\t13\t12\t0\n").Filter(9, [20, 23], new(), aliases);
        Require(sdk.Enemies.Single().Id == "e1" &&
                sdk.Actions.First(a => a.Kind == "attack").Target == "e1" &&
                sdk.Production.Count(q => q.State == "ready") == 2 &&
                sdk.Actions.Any(a => a.Kind == "place" && a.Type == "GAPOWR" && a.X == 9) &&
                sdk.Actions.Any(a => a.Category == "naval"), "complete SDK projection of macro options and visible targets");
        var fog = Parse(sdkHeader + sharing).Filter(10, [20, 23], new(), aliases);
        Require(fog.Enemies.Length == 0 && fog.Actions.All(a => a.Kind != "attack"), "hidden enemy and attack order removed");
        Require(Parse(sdkHeader + sharing + "t\t13\t12\t0\n").Filter(11, [20, 23], new(), aliases)
            .Enemies.Single().Id == "e2", "revealed enemy receives a new alias");

        const string policy = "YR1\t60\tplaying\t0\nv\t3\n" +
            "u\t11\t9\t9\nu\t12\t8\t8\nu\t13\t9\t8\n" +
            "o\t11\t9\t9\tinfantry\tSPY\t100\t100\n" +
            "o\t12\t8\t8\tinfantry\tENGINEER\t100\t100\n" +
            "o\t13\t9\t8\tvehicle\tMTNK\t100\t100\n" +
            "o\t20\t8\t9\tbuilding\tGAPOWR\t60\t100\n" +
            "e\t700\t13\t12\tbuilding\tGAPILE\t80\nt\t13\t12\t0\n" +
            "e\t701\t14\t12\tinfantry\tE1\t100\nt\t14\t12\t0\n" +
            "n\t800\t11\t12\tbuilding\tCAOILD\t100\nt\t11\t12\t0\n";
        const string permitted = "a\tinfiltrate\t11\t700\t0\na\tdisguise\t11\t701\t0\n" +
            "a\tcapture\t12\t800\t0\na\tcapture\t12\t700\t0\na\tengineer_repair\t12\t20\t0\n" +
            "a\tforce_attack\t13\t13\t12\na\tforce_attack_target\t13\t20\t0\n";
        var special = Parse(policy + permitted).Filter(12, [20, 23], new());
        Require(special.NeutralBuildings.Single().Id == "n1" && special.Enemies.Length == 2 &&
                special.Actions.Count(a => a.Kind == "force_attack") == 2 &&
                special.Actions.Single(a => a.Kind == "infiltrate").Target == "e1",
                "nested SDK policy: neutral capture, visible hostile infiltration, and scoped force fire");
        Reject(policy + "a\tinfiltrate\t11\t20\t0\n"); // self-spy
        Reject(policy + "a\tinfiltrate\t11\t800\t0\n"); // neutral is not a rival seat
        Reject(policy + "a\tcapture\t12\t20\t0\n"); // use explicit own repair
        Reject(policy + "a\tforce_attack\t13\t13\t11\n"); // no sight proof
        Reject(policy + "a\tforce_attack\t13\t512\t12\n");
        Reject(policy + "a\tforce_attack_target\t13\t13\t0\n");
        Reject(policy + "a\tattack\t20\t701\t0\n");
        Reject(policy + "a\tforce_attack\t20\t13\t12\n");
        Reject(policy + "a\tforce_attack_target\t20\t701\t0\n");
        Reject(policy.Replace("v\t3", "v\t2") + permitted);
        Require(Parse((policy + permitted).Replace("t\t11\t12\t0\n", ""))
            .Filter(13, [20, 23], new()).Actions.Count(a => a.Kind == "capture") == 1,
            "unproved neutral contact and its capture order cannot reach the bot");
        var skirmish = Parse("YR1\t12\tplaying\t0\nv\t3\ns\t1\t1\n");
        Require(skirmish.Skirmish is { Opponents: 1, Hard: 1 } &&
                !JsonSerializer.Serialize(skirmish.Filter(0, [10, 10], new()), Program.Json)
                    .Contains("skirmish", StringComparison.Ordinal),
                "native difficulty is referee-only evidence");
        Reject("YR1\t12\tplaying\t0\nv\t3\ns\t1\t2\n");
        Require(SkirmishOutcome(Phase.Win, false) is { Status: "invalid", Winner: null } &&
                SkirmishOutcome(Phase.Win, true) is { Status: "finished", Winner: "p1" } &&
                SkirmishOutcome(Phase.Loss, true) is { Status: "finished", Winner: "p2" } &&
                SkirmishOutcome(null, true) is null && Consensus(Phase.Win, null) is null,
                "a single result suffices only for a verified native skirmish");
        string transport = "YR1\t12\tplaying\t0\nv\t4\n"
            + "o\t10\t12\t13\tinfantry\tENGINEER\t75\t75\nu\t10\t12\t13\n"
            + "o\t11\t13\t13\tvehicle\tFV\t200\t200\nu\t11\t13\t13\n"
            + "o\t12\t14\t12\tnaval\tLCRF\t100\t100\nu\t12\t14\t12\n"
            + "o\t13\t15\t13\taircraft\tTRANS\t100\t100\nu\t13\t15\t13\n"
            + "o\t14\t16\t14\tvehicle\tFV\t200\t200\trepair\nu\t14\t16\t14\n"
            + "o\t15\t15\t14\tvehicle\tMTNK\t130\t300\nu\t15\t15\t14\n"
            + "a\tboard\t10\t11\t0\na\tboard\t10\t12\t0\na\tboard\t10\t13\t0\n"
            + "a\tunload\t14\t0\t0\tFV\tvehicle\na\trepair_vehicle\t14\t15\t0\n";
        var projectedTransport = Parse(transport).Filter(1, [15, 14], new());
        Require(projectedTransport.Actions.Count(a => a.Kind == "board" && a.Unit == "u1") == 3 &&
                projectedTransport.Units.Single(u => u.Id == "u5").Mode == "repair" &&
                projectedTransport.Actions.Any(a => a.Kind == "repair_vehicle" && a.Target == "u6"),
                "v4 transport uses only owned aliases and exposes the native IFV repair mode");
        Reject(transport.Replace("v\t4", "v\t3"));
        Reject(transport.Replace("a\tboard\t10\t11", "a\tboard\t10\t10"));
        Reject(transport.Replace("a\trepair_vehicle\t14\t15", "a\trepair_vehicle\t11\t15"));
        Reject(transport.Replace("130\t300", "300\t300"));
        CheckVeraViewAndOptions();

        string tests = Directory.CreateTempSubdirectory("ra-arena-self-test-").FullName;
        try
        {
            CheckGameDir(tests);
            var plan = MatchPlan.Create(new(), new() { ["one"] = "a.cpp-artifact", ["two"] = "b.cpp-artifact" },
                                        tests, null);
            Require(plan.Rounds[0].Seed == plan.Rounds[1].Seed &&
                    plan.Rounds[0].Bots[0] == plan.Rounds[1].Bots[1], "mirrored tournament schedule");
            string ini = Assets.SpawnText(plan.Settings, plan.Rounds[0], [31000, 31001], 0);
            Require(ini.Contains("Ip=127.0.0.1\r\nPort=31001", StringComparison.Ordinal) &&
                    ini.Contains("FogOfWar=No", StringComparison.Ordinal) &&
                    ini.Contains("IsSpectator=No", StringComparison.Ordinal), "native loopback config");
            string full = Assets.SpawnText(new ArenaConfig { Rules = "full" },
                plan.Rounds[0], [31000, 31001], 0);
            Require(full.Contains("Bases=Yes\r\nShortGame=Yes", StringComparison.Ordinal) &&
                    full.Contains("Crates=No", StringComparison.Ordinal) &&
                    full.Contains("UnitCount=0", StringComparison.Ordinal) &&
                    full.Contains("MCVRedeploy=No", StringComparison.Ordinal),
                    "full YR economy starts with native bases but cannot pack a yard up during a sale");
            Require(Assets.SpawnText(new ArenaConfig { Rules = "full", Crates = true },
                plan.Rounds[0], [31000, 31001], 0).Contains("Crates=Yes"), "enable crates in native rooms");
            var challenge = MatchPlan.Create(new ArenaConfig { Rules = "full", NativeAiSide = 8, Side = 6, Repeats = 2 },
                new() { ["alpha"] = "alpha.cpp-artifact" }, tests, null);
            string vsAi = Assets.SpawnText(challenge.Settings, challenge.Rounds[1], [31000, 31001], 0);
            Require(challenge.Bots.Count == 1 && challenge.Rounds[0].Bots is ["alpha", "native-brutal"] &&
                    vsAi.Contains("PlayerCount=1\r\nAIPlayers=1", StringComparison.Ordinal) &&
                    vsAi.Contains("Side=6", StringComparison.Ordinal) &&
                    vsAi.Contains("[HouseCountries]\r\nMulti2=8", StringComparison.Ordinal) &&
                    vsAi.Contains("[HouseHandicaps]\r\nMulti2=0", StringComparison.Ordinal) &&
                    vsAi.Contains("[SpawnLocations]\r\nMulti1=1\r\nMulti2=0", StringComparison.Ordinal) &&
                    !vsAi.Contains("[Other1]", StringComparison.Ordinal), "real native Brutal skirmish setup");
            var map = Path.Combine(tests, "source.map");
            var duel = Path.Combine(tests, "duel.map");
            string original = "[Map]\r\nSize=0,0,80,80\r\n[Waypoints]\r\n0=3001\r\n1=4002\r\n[Other]\r\n1=0000\r\n";
            File.WriteAllText(map, original, Encoding.Latin1);
            MapInput.Derive(map, duel, (5, 6), (7, 8));
            Require(File.ReadAllText(map, Encoding.Latin1) == original &&
                    File.ReadAllText(duel, Encoding.Latin1) ==
                    original.Replace("0=3001", "0=6005").Replace("1=4002", "1=8007"),
                    "duel map does not alter source or other map sections");
            CheckSeatAssets(tests, MapInput.Read(duel, [0, 1]), plan);
            await CheckUpstreamRejectsBadArchive(tests);
            NativeView.WriteOrder(tests, 1, view.Orders[0]);
            Require(File.ReadAllText(Path.Combine(tests, "arena-command.txt")) ==
                "1\tattack_move\t1054293\t11\t12\n", "native order mailbox");

            using (var worker = await BotPackagingTest.Start("projected-yr"))
                Require(await worker.DecideAsync(bot, 2000, CancellationToken.None) == "a8_0",
                        "v2 child retrieves only documented state");
            using (var worker = await BotPackagingTest.Start("economy"))
                Require(await worker.DecideAsync(sdk, 2000, CancellationToken.None) == "a9_1",
                        "v2 production, placement and visible targets");
            using (var worker = await BotPackagingTest.Start("neutral-capture"))
                Require(await worker.DecideAsync(special, 2000, CancellationToken.None) == "a12_2",
                        "v2 child selects neutral capture without mistaking it for an enemy");
            await BotPackagingTest.RunAsync(tests, bot, sdk, Require);
            await CheckVeraProtocolAsync(tests);
            await TraceSelfTest.RunAsync(tests);
            VideoSelfTest.Run();
            await CheckMultiAsync(bot);
            CheckYrBatch(tests);
        }
        finally
        {
            Directory.Delete(tests, recursive: true);
        }
        Console.WriteLine("Self-test passed: YR1 and VR1 views/visibility, CLI, timing, game directory, seats, scheduling, results, v2 bot processes and fake VERA host.");
    }

    private static async Task CheckMultiAsync(BotView yr)
    {
        const string header = "VR1\t0\tplaying\t0\nv\t6\n";
        const string actors = "o\t31\t10\t10\tvehicle\tMTNK\t100\t100\nu\t31\t10\t10\n" +
            "o\t32\t11\t10\tinfantry\tE1\t100\t100\nu\t32\t11\t10\n";
        const string caps = "c\t31\tmove,move_target,guard,stop\nc\t32\tscatter\n";
        const string timer = "W\tIronCurtainSpecial\tcharging\t2384\n";
        var vr = Parse(header + actors + caps + "w\tNukeSpecial\tcell\nw\tNoTarget\tnone\n" + timer)
            .Filter(2, [10, 10], new(), maxOrdersPerStep: 3);
        Require(vr.SuperweaponTimers is [{ Type: "IronCurtainSpecial", State: "charging", FramesRemaining: 2384 }] &&
                NativeView.ResolveRequest(vr, "r:2:superweapon:IronCurtainSpecial:10:10") is null,
            "a countdown is visible without authorizing a launch");
        Reject(header + timer + timer);
        Reject(header + timer.Replace("2384", "-1"));
        Reject(header.Replace("VR1", "YR1") + timer);
        Require(vr.Units[0].Capabilities!.Contains("move") && vr.MaxOrdersPerStep == 3 && yr.MaxOrdersPerStep == 1,
            "VR1 v6 actor capabilities and backend decision limits");
        Require(NativeView.ResolveRequest(vr, "r:2:move:31:15:15") is null &&
                NativeView.ResolveRequest(vr, "r:1:move:u1:15:15") is null &&
                NativeView.ResolveRequest(vr, "r:2:move_target:u1:e99") is null &&
                NativeView.ResolveRequest(vr, "r:2:move:u1:511:15") is { X: 511 },
            "parameterized requests accept current aliases and defer exact cell visibility to host");
        Reject(header.Replace("v\t6", "v\t5") + actors + caps);
        Reject(header + actors + caps + "c\t31\tstop\n");
        Reject(header + actors + "c\t99\tstop\n");
        Reject(header + actors + "c\t31\tprimary_factory\n");

        using (var worker = await BotPackagingTest.Start("batch"))
            Require((await worker.DecideOrdersAsync(vr, 2000, CancellationToken.None)) is
                ["r:2:move:u1:25:25", "r:2:scatter:u2", "r:2:superweapon:NoTarget"], "v2 batch and parameterized request shapes");
        foreach (string[] ids in new string[][]
        {
            ["r:2:stop:u1", "r:2:move:u1:12:9"], ["not-an-id"], ["wait"], ["r:2:move_target:u1:e999"],
        }) await BotPackagingTest.ExpectOutcomeAsync("ids", "refused", vr, Require, ids);
        await BotPackagingTest.ExpectOutcomeAsync("sparse", "refused", vr, Require);
        await BotPackagingTest.ExpectOutcomeAsync("too-many", "refused", yr, Require);
        using (var worker = await BotPackagingTest.Start("wait"))
        {
            var oversized = yr with
            {
                Terrain = Enumerable.Range(0, 50_000).Select(i => new TerrainCell(i % 512, i / 512, 5, true)).ToArray()
            };
            bool rejected = false;
            try { await worker.DecideOrdersAsync(oversized, 2000, CancellationToken.None); }
            catch (InvalidDataException e) when (e.Message.Contains("Arena observation")) { rejected = true; }
            Require(rejected && worker.ObservationWireBytes == 0,
                "referee rejects oversized public snapshots before delivery without forfeiting the bot");
            Require((await worker.DecideOrdersAsync(yr, 2000, CancellationToken.None)).Length == 0, "empty array waits");
        }
    }

    private static void CheckYrBatch(string directory)
    {
        directory = Directory.CreateDirectory(Path.Combine(directory, "yr-batch")).FullName;
        const string header = "YR1\t60\tplaying\t9\nv\t6\n";
        const string view = "o\t1\t10\t10\tvehicle\tMTNK\t100\t100\nu\t1\t10\t10\n" +
            "c\t1\tstop,move\nw\tNukeSpecial\tcell\nt\t10\t10\t0\na\tsell_wall\t0\t10\t10\na\tdetonate\t0\t1\t0\n";
        var yr6 = Parse(header + view);
        var projected = yr6.Filter(6, [10, 10], new(), maxOrdersPerStep: 128);
        Require(Parse(header + "t\t10\t10\t0\tobject\tTREE01\toverlay\tGASAND\n").Terrain is
            [{Object:"TREE01", Overlay:"GASAND"}], "YR6 visible terrain furniture");
        var resources = Parse(header + "t\t10\t10\t5\tgems\nt\t11\t10\t5\n").Filter(6, [10, 10], new());
        Require(resources.Terrain is [{ Kind: 5, Gems: true }, { Kind: 5, Gems: null }], "visible gems and unmarked ore");
        Reject(header + "t\t10\t10\t0\tgems\n");
        Reject(header + "t\t10\t10\t5\tunknown\n");
        Reject(header.Replace("YR1", "VR1") + "t\t10\t10\t5\tgems\n");
        Require(yr6.Ack == 9 && projected.MaxOrdersPerStep == 128 && projected.Superweapons is [{ Type: "NukeSpecial" }] &&
            NativeView.ResolveRequest(projected, "r:6:stop:u1") is not null && projected.Actions[2].Target == "u1",
            "YR1 v6 capabilities, current aliases, offers and limit");
        Reject(header.Replace("v\t6", "v\t4") + view);
        Reject(header + view + "c\t1\tstop\n");
        Reject(header + view + "a\tsell_wall\t0\t11\t10\n");
        Reject(header + view + "a\tdetonate\t0\t2\t0\n");
        Reject(header + "u\t2\t10\t10\nc\t2\tmove\n");
        var inbox = Path.Combine(directory, "arena-command.txt");
        Require(NativeView.WriteBatch(directory, 10, [new("stop", 1, 0, 0), new("superweapon", 0, 10, 11, "NukeSpecial")]) == 11 &&
            File.ReadAllText(inbox) == "10\tstop\t1\t0\t0\n11\tsuperweapon:NukeSpecial\t0\t10\t11\n", "YR batch wire format");
        try { NativeView.WriteBatch(directory, 12, [new("stop", 1, 0, 0)]); throw new InvalidOperationException("overwrote occupied YR mailbox"); }
        catch (IOException) { }
        Require(!Directory.EnumerateFiles(directory, ".arena-command-*.tmp").Any(), "YR batch cleans its private temporary file");
        File.Delete(inbox);
        Require(NativeView.WriteBatch(directory, 12, Enumerable.Repeat(new NativeOrder("stop", 1, 0, 0), 128).ToArray()) == 139 &&
            File.ReadAllLines(inbox).Length == 128, "YR batch upper bound and last sequence");
        Require(CncnetBackend.ValidAck(11, 139, Parse("YR1\t68\tplaying\t139\nv\t6\n").Ack) &&
            CncnetBackend.ValidAck(11, 139, 11) && !CncnetBackend.ValidAck(11, 139, 12) &&
            !CncnetBackend.ValidAck(11, 139, 140) && !CncnetBackend.ValidAck(11, 139, 10),
            "YR ACK may remain at previous batch or advance to last sequence; never intermediate or backward");
        File.Delete(inbox);
    }

    private static void CheckVeraViewAndOptions()
    {
        const string header = "VR1\t0\tplaying\t0\nv\t5\n";
        const string own = "o\t1\t10\t10\tvehicle\tMTNK\t99\t100\nu\t1\t10\t10\n";
        const string macro = "q\tbuilding\tGAPOWR\t100\tready\t0\nq\tinfantry\tE1\t25\tpaused\t0\nq\tvehicle\tFV\t10\tbuilding\t0\n" +
            "a\tproduce\t0\t0\t0\tE1\tinfantry\na\tplace\t0\t10\t11\tGAPOWR\tbuilding\n" +
            "a\tcancel\t0\t0\t0\tGAPOWR\tbuilding\na\thold\t0\t0\t0\tFV\tvehicle\n" +
            "a\tresume\t0\t0\t0\tE1\tinfantry\n";
        var view = Parse(header + own + macro + "e\t23\t11\t10\tvehicle\tMTNK\t75\nt\t11\t10\t0\na\tattack\t1\t23\t0\n")
            .Filter(0, [10, 10], new());
        Require(view.Actions.Single(a => a.Kind == "produce").Type == "E1" &&
                view.Actions.Single(a => a.Kind == "attack").Target == "e1" && view.Units[0].Health == 100 &&
                view.Actions.Single(a => a.Kind == "place").X == 10, "VR1 v5 projects the same bot view");
        Require(Parse("VR1\t4\tdraw\t0\nv\t5\n") is { Phase: Phase.Draw, SdkVersion: 5 }, "VERA terminal version");
        const string gemHeader = "VR1\t0\tplaying\t0\nv\t6\n";
        var sampled = gemHeader + "o\t4\t10\t10\tvehicle\tMTNK\t80\t100\tcombat\t193\t65\t84\t1065353216\t23\t-1\t-1\n" +
            "t\t10\t10\t5\tground\t2\t1\t0\t9\t300" + string.Concat(Enumerable.Repeat("\t731", 13)) + "\n" +
            "t\t17\t10\t5\tground\t2\t0\t1\t9\t100" + string.Concat(Enumerable.Repeat("\t731", 13)) + "\n";
        var blockedZones = NativeView.VisibleZones([new(1, 1, 0, Zones: [0, 1, -1, 65535, 2, 2, 2, 2, 2, 2, 2, 2, 2])]);
        Require(blockedZones[0].Zones is [-1, -1, -1, -1, 1, ..], "reserved raw zones are impassable");
        var combatAliases = new EnemyAliases();
        var combat = NativeView.ParseVera(sampled + "e\t23\t10\t10\tvehicle\tMTNK\t75\n", observations: true)
            .Filter(0, [1,1], new(), combatAliases);
        Require(combat.Units.Single() is { WeaponReady: true, TargetInRange: true, CanFireAtTarget: true,
            Facing: 65, TurretFacing: 84, Experience: 100 } && combat.Units[0].Target == combat.Enemies.Single().Id,
            "use current visible combat alias");
        Require(combat.Terrain[0] is { Ore: 300, BridgeDeck: 1, Passable: 9, Height: 2, Obstructed: false } &&
            combat.Terrain[0].Zones![0] != combat.Terrain[1].Zones![0], "hide connectivity through fog");
        var hidden = NativeView.ParseVera(sampled, observations: true).Filter(1, [1,1], new(), combatAliases);
        Require(hidden.Units.Single() is { Target: null, TargetInRange: false, CanFireAtTarget: false },
            "lost contact must suppress target and firing state");
        var gems = NativeView.ParseVera(gemHeader + "t\t10\t10\t5\tgems\nt\t11\t10\t5\n", terrainGems: true);
        Require(gems.Terrain is [{ Kind: 5, Gems: true }, { Kind: 5, Gems: null }],
            "negotiated VERA gem rows match the YR bridge projection");
        RejectVera(gemHeader + "t\t10\t10\t5\tgems\n", terrainGems: false);
        RejectVera(gemHeader + "t\t10\t10\t0\tgems\n", terrainGems: true);
        RejectVera(gemHeader + "t\t10\t10\t5\tunknown\n", terrainGems: true);
        RejectVera(gemHeader.Replace("v\t6", "v\t5") + "t\t10\t10\t5\tgems\n", terrainGems: true);
        var mirror = new TerrainMirror();
        string head = "VR1\t0\tplaying\t0\nv\t6\n";
        var surveyMirror = new TerrainMirror();
        const string surveyHead = "D\t1\nM\nm\t10\t10\tggggg\n";
        const string sampledSite = "t\t10\t10\t0\tsite\t1048832\tground\t2\t1\t0\t95\t0\n";
        const string sparse = "t\t11\t10\t0\tsparse\t1024\n";
        NativeView Survey(string lines, TerrainMirror? cache = null) =>
            NativeView.ParseVera(head + lines, mirror: cache, observations: true, terrainIntel: true);
        var surveyView = Survey(surveyHead + sampledSite + sparse, surveyMirror).Filter(0, [10,10], new());
        Require(surveyView is { TerrainStatus: 1, Obstacles: [5131,1024], Terrain: [{DeckZone:1}] },
            "sparse obstacle is not an action anchor");
        var gone = Survey("D\t0\nM\nm\t10\t10\tg0\nr\t11\t10\n", surveyMirror).Filter(1,[10,10],new());
        Require(gone.Obstacles is null && gone.Terrain.Length == 1, "lost sight removes sparse marks");
        foreach (var bad in new[] { surveyHead.Replace("ggggg","g0ggg") + sparse,
            surveyHead.Replace("ggggg","fgggg") + sampledSite, surveyHead + sparse.Replace("1024","262144") })
        {
            try { Survey(bad); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Accepted hidden or forged survey");
        }
        var ground = NativeView.SurveyCells([gone.Terrain[0] with { DeckZone=null },
            gone.Terrain[0] with { X=11, DeckZone=null }, gone.Terrain[0] with { X=13, DeckZone=null }],
            [new("u1",11,10,"vehicle","SMCV",100)]);
        Require(ground[0].DeckZone == ground[1].DeckZone && ground[2].DeckZone != ground[0].DeckZone &&
            (ground[1].SiteFlags & (1<<18)) != 0 && (ground[0].SiteFlags & (1<<18)) == 0,
            "visible decks split at unsampled gaps and occupancy uses projected units");
        var full = NativeView.ParseVera(head + "t\t11\t10\t0\nt\t3\t2\t5\n", mirror: mirror);
        var kept = NativeView.ParseVera(head + "e\t23\t11\t10\tvehicle\tMTNK\t75\n", mirror: mirror);
        var moved = NativeView.ParseVera(head + "t\t3\t2\t0\nr\t11\t10\n", mirror: mirror);
        Require(NativeView.ParseVera("VR1\t9\twin\t0\nv\t6\n", mirror: mirror) is { Phase: Phase.Win, Terrain: [] },
            "terminal view under terrain delta carries no rebuilt terrain");
        Require(full.Terrain.Select(t => (t.X, t.Y, t.Kind)).SequenceEqual([(3, 2, 5), (11, 10, 0)]) &&
                kept.Terrain.Length == 2 && kept.Enemies.Single().Id == 23 &&
                moved.Terrain is [{ X: 3, Y: 2, Kind: 0 }], "terrain delta rebuilds the visible set and keeps contact proofs");
        foreach (string bad in new[] { "r\t50\t50\n", "t\t1\t1\t0\nt\t1\t1\t0\n", "t\t1\t1\t0\nr\t1\t1\n", "t\t1\t1\n" })
        {
            try { NativeView.ParseVera(head + bad, mirror: new TerrainMirror()); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Terrain delta accepted an invalid row: " + bad);
        }
        const string boat = "o\t9\t10\t10\tnaval\tSAPC\t200\t300\ttransport\t1\t12\t3\tveterancy\t1\n";
        var embarked = NativeView.ParseVera(head + boat, transportCargo: true).Filter(0, [10, 10], new());
        Require(embarked.Units is [{ Occupants: 1, Capacity: 12, PassengerSizeUsed: 3, Veterancy: 1, Cargo: null }],
            "own transport reports passenger count separately from size");
        int bufferSize = 1024;
        var encoded = BotSession.EncodeObservation(embarked, "view-v5", ref bufferSize);
        Require(Encoding.UTF8.GetString(encoded.Span).Contains("\"passengerSizeUsed\":3"),
            "weighted loads survive binary fallback");
        var emptyBoat = NativeView.ParseVera(head + boat.Replace("1\t12\t3", "0\t12\t0"), transportCargo: true)
            .Filter(0, [10, 10], new());
        Require(emptyBoat.Units is [{ Occupants: 0, Capacity: 12, PassengerSizeUsed: null }] &&
            !BinaryBotView.RequiresJson(emptyBoat), "empty transport is observable on legacy VIEW");
        Require(BotSession.EncodeObservation(emptyBoat, "view-v5", ref bufferSize).Span.StartsWith("VIEW5 "u8),
            "unweighted transport loads use the existing VIEW5 layout");
        RejectVera(head + boat, terrainGems: false);
        foreach (string invalid in new[] { boat.Replace("naval", "building"), boat.Replace("1\t12\t3", "1\t12\t13"),
            boat.Replace("1\t12\t3", "0\t12\t1"), boat.Replace("veterancy\t1", "transport\t1\t12\t3") })
        {
            try { NativeView.ParseVera(head + invalid, transportCargo: true); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Invalid transport row accepted: " + invalid);
        }
        const string conscript = "o\t3\t11\t10\tinfantry\tE2\t1\t100\nu\t3\t11\t10\nc\t3\tboard\n";
        const string transport = "o\t9\t10\t10\tnaval\tSAPC\t200\t300\ttransport\t0\t12\t0\tstate\tGuard\t0\t-1\t-1\t-1\t-1\t-1\nu\t9\t10\t10\n";
        var aliases = new Dictionary<int, string>();
        var before = NativeView.ParseVera(head + conscript + transport, unitState: true).Filter(0, [10, 10], aliases);
        Require(before.Units[0].Health == 5 && before.Units[1].Passengers is [] &&
            NativeView.ResolveRequest(before, "r:0:board:u1:u2") is { Target: "u2" } &&
            NativeView.ResolveRequest(before, "r:0:board:u1:u1") is null, "direct board and live minimum health");
        var loaded = transport.Replace("0\t12\t0", "1\t12\t1").Replace("\nu\t9", "\trider\t3\nu\t9");
        var after = NativeView.ParseVera(head + loaded, unitState: true).Filter(1, [10, 10], aliases);
        Require(after.Units is [{ Id: "u2", Passengers: ["u1"], Mission: "Guard", Moving: false, DestinationX: null }] &&
            NativeView.ResolveRequest(after, "r:1:board:u1:u2") is null, "passenger alias survives without command authority");
        foreach (var malformed in new[] { conscript + loaded, loaded.Replace("rider\t3", "rider\t9"),
            loaded.Replace("Guard\t0", "Move\t2"), loaded.Replace("Guard\t0\t-1", "Move\t1\t5") })
        {
            try { NativeView.ParseVera(head + malformed, unitState: true); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Malformed mobile state accepted");
        }
        var history = new IdentityHistory();
        var seat = new Dictionary<int, string>();
        BotView Snapshot(int tick, string rows, bool complete = true) =>
            NativeView.ParseVera($"VR1\t{tick * 16}\tplaying\t0\nv\t6\n" + rows + (complete ? "Z\n" : ""),
                mapObjects: true, unitState: true, identity: true).Filter(tick, [10,10], seat, history: history);
        const string trucks = "o\t30\t11\t10\tvehicle\tAMCV\t1\t2\no\t40\t11\t11\tvehicle\tAMCV\t1\t2\n";
        const string bases = "o\t50\t11\t10\tbuilding\tGACNST\t1\t2\no\t60\t11\t11\tbuilding\tGACNST\t1\t2\n";
        Require(Snapshot(0, trucks).IdentityEvents is [{ Kind: "snapshot" }], "fresh seat identity");
        var yards = Snapshot(1, bases + "Z\t8\t40\t50\tdeploy\nZ\t9\t30\t60\tdeploy\n");
        Require(yards.IdentityEvents is [{ Kind: "interval", Frame: 0 },
            { FromId: "u2", ToId: "u3", Frame: 8 }, { FromId: "u1", ToId: "u4", Frame: 9 }],
            "adjacent conversions use engine pairs");
        var packed = Snapshot(2, "o\t70\t11\t10\tvehicle\tAMCV\t1\t2\nZ\t32\t60\t70\tundeploy\n");
        Require(packed.IdentityEvents is [_, { Cause: "undeploy", FromId: "u4", ToId: "u5" }], "pack");
        Require(Snapshot(3, bases.Replace("50", "80").Replace("60", "90")).IdentityEvents is [{ Kind: "interval" }],
            "no inference from type and location");
        var garrison = Snapshot(4, "o\t99\t10\t10\tbuilding\tCAHSE07\t1\t2\tgarrison\t1\t5\nG\t99\t3\n");
        Require(garrison.Buildings is [{ Passengers: ["u9"] }] && NativeView.ResolveRequest(garrison, "r:4:march:u9:10:11") is null,
            "garrison is memory only");
        Require(Snapshot(5, conscript, false) is { Units: [{ Id: "u9" }], IdentityEvents: [{ Kind: "gap" }] },
            "missing batch retains stable own alias");
        Require(Snapshot(6, "o\t99\t10\t10\tbuilding\tCAHSE07\t1\t2\tgarrison\t0\t5\n").Buildings[0].Passengers is [],
            "confirmed empty garrison");
        foreach (var invalid in new[] { "Z\t96\t99\t3\tdeploy\n", "Z\t100\t3\t99\tdeploy\n", "G\t3\t99\n" })
        {
            try { Snapshot(7, conscript + invalid); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Invalid identity accepted");
        }
        var transfer = Snapshot(7, "o\t100\t10\t10\tbuilding\tYAPOWR\t1\t2\nB\t100\t3\nZ\t98\t99\t0\tlost\nZ\t99\t0\t100\tgained\n");
        Require(transfer.IdentityEvents is [_, { Kind: "lost", FromId: "u8", ToId: null },
            { Kind: "gained", FromId: null, ToId: "u10" }] && transfer.Buildings[0].Passengers is ["u9"],
            "ownership emits only own endpoints and reactor occupants");
        Require(Snapshot(8, "Z\t115\t100\t0\tsold\n").IdentityEvents is [_, { Kind: "sold", FromId: "u10" }],
            "sale is distinct from destruction");
        var simultaneous = Snapshot(9, "o\t101\t1\t2\tinfantry\tE2\t1\t2\no\t102\t1\t2\tinfantry\tE2\t1\t2\n" +
            "K\t1\t129\tinfantry\tE2\treleased\t102\nK\t2\t129\tbuilding\tGAPOWR\tready\t0\n");
        Require(simultaneous.ProductionJobs is [{ JobId: "j1", Products: ["u12"] }, { JobId: "j2", Products: [] }],
            "only the confirmed delivery is linked, never the other same-type object");
        var retry = Snapshot(10, "o\t103\t1\t2\tbuilding\tGAPOWR\t1\t2\nK\t2\t129\tbuilding\tGAPOWR\tplaced\t103\n" +
            "K\t3\t145\tinfantry\tE2\tcancelled\t0\nK\t4\t146\tinfantry\tE2\tqueued\t0\n");
        Require(retry.ProductionJobs is [{ JobId: "j2", Products: ["u13"] }, { State: "cancelled" }, { JobId: "j4" }],
            "placement retry, cancellation and requeue");
        string furniture = head + "o\t5\t13\t12\tbuilding\tCAHSE07\t100\t100\tgarrison\t2\t5\n" +
            "t\t10\t10\t0\tobject\tTREE01\nt\t11\t10\t5\tgems\toverlay\tGASAND\nt\t13\t12\t0\nt\t14\t12\t0\n" +
            "n\t7\t14\t12\tbuilding\tCAHSE07\t100\tgarrison\t5\n";
        var marked = NativeView.ParseVera(furniture, terrainGems: true, mapObjects: true).Filter(0, [10, 10], new());
        Require(marked.Terrain is [{ Object: "TREE01", Overlay: null }, { Gems: true, Overlay: "GASAND" }, ..] &&
                marked.Buildings is [{ Occupants: 2, Capacity: 5 }] && marked.NeutralBuildings is [{ Capacity: 5, Occupants: null }],
            "negotiated map objects mark terrain and garrison capacity");
        foreach (string bad in new[] { "t\t10\t10\t0\tobject\tTREE01\n", "t\t10\t10\t0\toverlay\tGASAND\tobject\tTREE01\n" })
        {
            try { NativeView.ParseVera(head + bad, mapObjects: bad.Contains("overlay")); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Map object marks accepted out of order or unnegotiated: " + bad);
        }
        Reject("ZR1\t0\tplaying\t0\nv\t5\n");
        Reject("YR1\t0\tplaying\t0\nv\t5\n");
        Reject(header.Replace("v\t5", "v\t4"));
        Reject(header + "v\t5\n");
        Reject(header.Replace("playing", "win") + own);
        Reject(header + "s\t1\t1\n");
        Reject(header + "u\t1\t10\t10\n");
        Reject(header + own.Replace("\t1\t", "\t0\t"));
        Reject(header + macro.Replace("produce\t0\t0\t0", "produce\t16\t0\t0"));
        Reject(header + macro.Replace("place\t0\t10\t11", "place\t42\t10\t11"));
        Reject(header + macro.Replace("cancel\t0\t0\t0\tGAPOWR", "cancel\t0\t0\t0\tGAPILE"));
        Reject(header + own + "a\tmove\t9\t3\t4\n");
        Reject(header + own + "a\tattack\t1\t9\t0\n");
        Reject(header + own + "e\t23\t11\t10\tvehicle\tMTNK\t75\n");
        Reject(header + macro.Replace("hold\t0\t0\t0\tFV\tvehicle", "hold\t0\t0\t0\tGAPOWR\tbuilding"));
        Reject(header + macro.Replace("resume\t0\t0\t0\tE1\tinfantry", "resume\t0\t0\t0\tFV\tvehicle"));
        Reject(header + macro + "q\tinfantry\tENGINEER\t10\tpaused\t0\n");
        const string actors = "o\t2\t10\t11\tinfantry\tSPY\t100\t100\nu\t2\t10\t11\n" +
            "o\t3\t12\t11\tinfantry\tENGINEER\t100\t100\nu\t3\t12\t11\n" +
            "o\t4\t12\t12\tvehicle\tFV\t100\t100\trepair\nu\t4\t12\t12\n" +
            "o\t5\t13\t12\tbuilding\tGAPILE\t60\t100\n";
        const string contacts = "e\t6\t14\t12\tbuilding\tGAPILE\t80\nn\t7\t15\t12\tbuilding\tCAOILD\t100\n" +
            "e\t8\t16\t12\tinfantry\tE1\t100\n";
        const string cells = "t\t10\t10\t0\nt\t12\t12\t0\nt\t13\t12\t0\nt\t14\t12\t0\nt\t15\t12\t0\nt\t16\t12\t0\n";
        ProtocolTest.CheckCandidates(gemHeader + own + actors + cells + contacts +
            macro[..macro.IndexOf("a\tproduce", StringComparison.Ordinal)], Require);
        string fixture = header + own + actors + cells + contacts;
        string[] special = ["harvest\t1\t13\t12", "force_attack\t1\t13\t12", "force_attack_target\t1\t5\t0",
            "capture\t3\t7\t0", "capture\t3\t6\t0", "engineer_repair\t3\t5\t0", "infiltrate\t2\t6\t0",
            "disguise\t2\t8\t0", "board\t3\t4\t0", "unload\t4\t0\t0", "repair_vehicle\t4\t1\t0", "repair\t5\t0\t0", "sell\t5\t0\t0"];
        var expanded = Parse(fixture + string.Concat(special.Select(s => $"a\t{s}\n"))).Filter(0, [10, 10], new());
        Require(expanded.Actions.Length == special.Length + 1 && expanded.Units.Single(u => u.Type == "FV").Mode == "repair" &&
            expanded.Actions.Single(o => o.Kind == "capture" && o.Target!.StartsWith('n')).Target == "n1" &&
            expanded.Actions.Single(o => o.Kind == "sell").Type == "GAPILE", "v5 special actions and repair IFV mode");
        foreach (var invalid in new[] { "infiltrate\t2\t5\t0", "infiltrate\t2\t7\t0", "capture\t3\t5\t0",
            "disguise\t2\t2\t0", "force_attack\t1\t3\t4", "force_attack\t1\t512\t12", "harvest\t1\t0\t512",
            "force_attack_target\t1\t2\t0", "board\t3\t4\t1", "board\t4\t4\t0", "sell\t6\t0\t0" })
            Reject(fixture + $"a\t{invalid}\n");
        Reject(fixture.Replace("100\trepair", "100") + "a\trepair_vehicle\t4\t1\t0\n");
        Reject(fixture.Replace("vehicle\tFV", "vehicle\tMTNK"));

        var defaults = OptionsFor(new());
        Require(defaults is { Engine: "vera", Timing: { Mode: "lockstep", Ranked: true, BotCpuMs: 800, BotWallMs: 8000 } },
            "default engine and timing");
        var cppPlan = new MatchPlan(new(), new() { ["bot"] = new("cpp", "staged") }, []);
        var exePlan = cppPlan with { Bots = new() { ["bot"] = new("exe", "development") } };
        var review = OptionsFor(new(), "--review");
        review.ValidateCppRun(exePlan, true, false);
        review.ValidateCppRun(exePlan with { Settings = new() { TrustedBots = true } }, false, false);
        Require(exePlan.Bots["bot"].Redact, "review does not expose exe trace or private metadata");
        RejectReview(review, exePlan with { Bots = new() { ["bot"] = new("exe", "private", Hidden: true) } });
        RejectReview(OptionsFor(new(), "--review", "--ranked-cpp"), cppPlan);
        static void RejectReview(RunOptions options, MatchPlan plan)
        {
            try { options.ValidateCppRun(plan, false, false); }
            catch (ArgumentException e) when (e.Message.StartsWith("--review", StringComparison.Ordinal)) { return; }
            throw new InvalidOperationException("Expected review rejection");
        }
        var cppGate = OptionsFor(new(), "--ranked-cpp");
        Require(cppGate.UsesCompetitionLimits(cppPlan) && defaults.Timing == CompetitionLimits.Clock,
            "practice, mixed and C++ ranking share a clock");
        foreach (var (option, value) in new[] { ("--bot-cpu-ms", "600"), ("--bot-cpu-bank", "20"),
            ("--bot-cpu-ms", "2000"), ("--bot-cpu-bank", "0"),
            ("--bot-wall-ms", "4000"), ("--bot-hard-wall-ms", "33000") })
        {
            var changed = OptionsFor(new(), "--ranked-cpp", option, value);
            Require(!changed.Timing.Ranked && !changed.IsRanked(cppPlan), $"custom timing cannot rank: {option}");
            try { changed.ValidateCppRun(cppPlan, false, false); }
            catch (ArgumentException e) when (e.Message.StartsWith("--ranked-cpp requires botMs=", StringComparison.Ordinal)) { continue; }
            throw new InvalidOperationException($"ranked clock override accepted: {option}");
        }
        Require(!cppGate.UsesCompetitionLimits(cppPlan with { Settings = new() { BotMs = 600 } }),
            "legacy room cannot hide a different budget");
        Require(!cppGate.UsesCompetitionLimits(cppPlan with { Settings = new() { IntervalFrames = 8 } }),
            "more frequent decisions cannot double a ranked clock");
        Require(!cppGate.UsesCompetitionLimits(cppPlan with { Settings = new() { WorkerMemoryMb = 512 } }) &&
            !cppGate.UsesCompetitionLimits(cppPlan with { Settings = new() { WorkerMemoryMb = 128 } }),
            "ranked rooms cannot change the per-seat memory limit");
        Require(!cppGate.UsesCompetitionLimits(cppPlan with { Settings = new() { MatchSeconds = 5 } }) &&
            !cppGate.UsesCompetitionLimits(cppPlan with { Settings = new() { LoadSeconds = 300 } }),
            "ranked rooms cannot override the match wall");
        Require(OptionsFor(new(), "--bot-cpu-bank", "0").Timing is { BotCpuBankSeconds: null, BotCpuPeakMs: null } &&
            OptionsFor(new(), "--no-cpu-limit").Timing is { BotCpuBankSeconds: null, BotCpuPeakMs: null },
            "disabling the reserve or CPU checks clears the peak");
        Require(OptionsFor(new() { BotMs = 600 }).Timing is { BotCpuMs: 600, BotWallMs: 2400, BotCpuBankSeconds: null },
            "unranked legacy experiments retain their own CPU limits");
        Require(!defaults.IsRanked(exePlan) && !cppGate.IsRanked(exePlan) && !defaults.IsRanked(cppPlan) &&
            cppGate.IsRanked(cppPlan) && !cppGate.IsRanked(cppPlan with { Settings = new() { TrustedBots = true } }),
            "only explicit staged C++ runs can rank without a mixed policy");
        RejectOptions(new(), "--ranked-mixed", "standalone");
        var compat = OptionsFor(new(), "--engine", "cncnet", "--runtime", "x", "--bridge", "y");
        using var backend = compat.CreateBackend(new(), ".", null);
        Require(backend is CncnetBackend && backend.EffectiveTiming("lockstep") == "realtime", "compat engine selection");
        var times = OptionsFor(new(), "--timing", "realtime", "--bot-cpu-ms", "5", "--bot-wall-ms", "20", "--bot-cpu-bank", "1.25");
        Require(times.Timing is { Mode: "realtime", BotCpuMs: 5, BotWallMs: 20, BotCpuBankSeconds: 1.25 }, "timing flags");
        Require(!OptionsFor(new(), "--no-cpu-limit").Timing.Ranked, "unlimited matches are unranked");
        RejectOptions(new(), "--engine", "other");
        RejectOptions(new(), "--runtime", "x");
        RejectOptions(new(), "--bridge", "x");
        RejectOptions(new(), "--engine", "cncnet", "--vera-host", "x");
        Require(OptionsFor(new() { Rules = "full", NativeAiSide = 1 }, "--engine", "vera").Engine == "vera",
            "VERA accepts native skirmish");
        RejectOptions(new(), "--timing", "other");
        RejectOptions(new(), "--bot-cpu-ms", "0");
        RejectOptions(new(), "--bot-wall-ms", "no");
        RejectOptions(new(), "--bot-first-wall-ms", "100");
        RejectOptions(new(), "--bot-hard-wall-ms", "2000");
        RejectOptions(new(), "--max-platform-stalls", "-1");
        RejectOptions(new(), "--unknown-option", "custom");
        RejectOptions(new(), "--bot-cpu-bank", "NaN");
        RejectOptions(new(), "--no-cpu-limit", "--bot-cpu-ms", "1");
        RejectOptions(new(), "--no-cpu-limit", "--no-cpu-limit");

        var budget = new CpuBudget(Ms(5), Ms(10));
        Require(!budget.Exceeded(Ms(5)) && budget.Charge(Ms(3)) == budget, "no bank charges below cap");
        Require(!budget.Exceeded(Ms(9)), "bank allows overage");
        budget = budget.Charge(Ms(9));
        Require(budget.Remaining == Ms(6) && budget.Exceeded(Ms(11)) && !budget.Exceeded(Ms(10)), "bank exhaustion");
        Require(new CpuBudget(Ms(5), null).Exceeded(Ms(6)), "limit without a bank");
        var timingDefaults = OptionsFor(new()).Timing;
        Require(timingDefaults is { BotCpuMs: 800, BotCpuBankSeconds: 30, BotCpuPeakMs: 4000,
            BotWallMs: 8000, BotFirstWallMs: 16000, BotHardWallMs: 32000, MaxPlatformStalls: 3 },
            "lockstep budget defaults");
        var seatBudget = CpuBudget.From(timingDefaults);
        RejectOptions(new(), "--bot-cpu-ms", "2001");
        Require(!seatBudget.Exceeded(Ms(4000)) && seatBudget.Exceeded(Ms(4001)) &&
            DecisionLimits.Classify(seatBudget, Ms(4001), Ms(33000), 8000, true) == DecisionBudget.CpuLimit,
            "a fresh bank cannot hide a single CPU spike, even during a platform stall");
        var bursts = seatBudget;
        for (int i = 0; i < 9; ++i)
        {
            Require(!bursts.Exceeded(Ms(4000)), "short burst covered by the remaining reserve");
            bursts = bursts.Charge(Ms(4000));
        }
        Require(bursts.Remaining == Ms(1200) && bursts.Exceeded(Ms(4000)), "a tenth full burst exhausts the reserve");
        for (int i = 0; i < 24; ++i) seatBudget = seatBudget.Charge(Ms(2000));
        Require(seatBudget.Remaining == Ms(1200) && seatBudget.Charge(Ms(1)) == seatBudget &&
            !seatBudget.Exceeded(Ms(1999)) && seatBudget.Exceeded(Ms(2000)) &&
            CpuBudget.From(timingDefaults).Remaining == Ms(30000),
            "reserve belongs to one seat in one game, charges only overages and does not refill");
        Require(DecisionLimits.Classify(budget, Ms(5), Ms(600), 600, false) == DecisionBudget.WithinBudget &&
            DecisionLimits.Classify(budget, Ms(10), Ms(601), 600, false) == DecisionBudget.PlatformStall &&
            DecisionLimits.Classify(budget, Ms(11), Ms(601), 600, true) == DecisionBudget.CpuLimit &&
            DecisionLimits.Classify(budget, Ms(5), Ms(10000), 600, true) == DecisionBudget.HardPlatformStall &&
            DecisionLimits.Classify(null, null, Ms(10000), 600, true) == DecisionBudget.HardPlatformStall,
            "CPU bank takes precedence and stalls are distinct from bot faults");

        static TimeSpan Ms(int n) => TimeSpan.FromMilliseconds(n);
        static RunOptions OptionsFor(ArenaConfig cfg, params string[] args) => RunOptions.Parse(new(["--out", "unused", .. args]), cfg);
        static void RejectOptions(ArenaConfig cfg, params string[] args)
        {
            try { OptionsFor(cfg, args); }
            catch (ArgumentException) { return; }
            throw new InvalidOperationException("Self-test accepted invalid run options");
        }
    }

    private static void CheckLinuxCgroupSupport()
    {
        var cppSpec = new BotSpec("cpp", "staged");
        var linuxCgroup = BotLaunch.Resolve(cppSpec, windows: false, linux: true);
        Require(linuxCgroup is { WorkerKind: "cpp-cgroup", Sandbox: BotSandbox.LinuxCgroup, LinuxCgroup: true, Isolated: true, AppContainer: false, CanNegotiateBinary: true },
            "Linux C++ bots default to cgroups isolation");
        var linuxUnsandboxed = BotLaunch.Resolve(cppSpec with { AllowUnsandboxedCpp = true }, windows: false, linux: true);
        Require(linuxUnsandboxed is { WorkerKind: "cpp-unsandboxed", Sandbox: BotSandbox.None, Isolated: false },
            "Linux --allow-unsandboxed-cpp selects unsandboxed dev worker");
        var winAppContainer = BotLaunch.Resolve(cppSpec, windows: true, linux: false);
        Require(winAppContainer is { WorkerKind: "cpp-appcontainer", Sandbox: BotSandbox.WindowsAppContainer, AppContainer: true, Isolated: true },
            "Windows C++ bots keep AppContainer isolation");

        Require(CppBotArtifact.IsRankedToolchain("linux-x64", "g++-13") &&
                CppBotArtifact.IsRankedToolchain("linux-x64", "clang++-18") &&
                !CppBotArtifact.IsRankedToolchain("linux-x64", "msvc-19.44") &&
                !CppBotArtifact.IsRankedToolchain("linux-x64", "fixture") &&
                CppBotArtifact.IsRankedToolchain("win-x64", "msvc-19.44") &&
                !CppBotArtifact.IsRankedToolchain("win-x64", "g++-13"),
            "ranked toolchain check enforces platform-appropriate pinned compilers");

        Require(LinuxCppSandbox.ParseCgroupV2Path("0::/system.slice/ra-arena-elo.service\n") == "/system.slice/ra-arena-elo.service",
            "parse cgroups v2 path from /proc/self/cgroup");
        Require(LinuxCppSandbox.ParseCgroupV2Path("12:memory:/legacy\n0::/\n") == "/",
            "parse unified root cgroup alongside hybrid lines");
        Require(LinuxCppSandbox.ParseCgroupV2Path("1:name=systemd:/foo\n") is null,
            "reject cgroups v1-only /proc/self/cgroup");
        Require(LinuxCppSandbox.HasControllers("cpuset cpu io memory pids", "memory", "pids") &&
                !LinuxCppSandbox.HasControllers("cpu io memory", "memory", "pids"),
            "controller membership parsing");
        Require(LinuxCppSandbox.ParseCpuUsageUsec("usage_usec 123456\nuser_usec 100000\nsystem_usec 23456\n") == 123456UL &&
                LinuxCppSandbox.ParseCpuUsageUsec("user_usec 100\n") is null,
            "parse usage_usec from cgroups v2 cpu.stat");
        Require(LinuxCppSandbox.ParseNetnsMode(null) == LinuxNetnsMode.Auto &&
                LinuxCppSandbox.ParseNetnsMode("required") == LinuxNetnsMode.Required &&
                LinuxCppSandbox.ParseNetnsMode("off") == LinuxNetnsMode.Off,
            "parse RA_ARENA_LINUX_NETNS modes");
        bool badNetns = false;
        try { _ = LinuxCppSandbox.ParseNetnsMode("bogus"); }
        catch (SandboxHostException) { badNetns = true; }
        Require(badNetns, "reject unknown RA_ARENA_LINUX_NETNS values");

        string plainCmd = LinuxCppSandbox.BuildShellCommand(null);
        Require(plainCmd.Contains("echo \"$$\" > \"$1\"", StringComparison.Ordinal) &&
                plainCmd.Contains("ulimit -c 0", StringComparison.Ordinal) &&
                plainCmd.Contains("ulimit -s 8192", StringComparison.Ordinal) &&
                plainCmd.Contains("ulimit -f 0", StringComparison.Ordinal) &&
                plainCmd.EndsWith("exec \"$2\"", StringComparison.Ordinal),
            "cgroups shell bootstrap confines before exec without interpolating paths");
        string netnsCmd = LinuxCppSandbox.BuildShellCommand("--user --map-root-user --net");
        Require(netnsCmd.EndsWith("exec unshare --user --map-root-user --net -- \"$2\"", StringComparison.Ordinal),
            "cgroups shell bootstrap chains unshare via exec");

        bool badPath = false;
        try { _ = LinuxCppSandbox.CombineCgroupPath("/sys/fs/cgroup", "/a/../b"); }
        catch (SandboxHostException) { badPath = true; }
        Require(badPath, "reject parent traversal in cgroup path");
    }

    private static void CheckOnlineSpawn()
    {
        const string solo = "[Settings]\r\nName=Local\r\nPlayerCount=1\r\nAIPlayers=1\r\nScenario=spawnmap.ini\r\n";
        const string lan = "[Settings]\nName=Local\nPlayerCount=2\nSourceIndex=1\nScenario=spawnmap.ini\n" +
            "[Other1]\nName=Peer\nSourceIndex=0\nIp=127.0.0.1\nPort=35001\n";
        var skirmish = OnlineSpawn.Parse(solo);
        skirmish.Authorize(false);
        Require(skirmish is { Name: "Local", SourceIndex: null, Skirmish: true }, "spawn.ini local skirmish house");
        var loopback = OnlineSpawn.Parse(lan);
        loopback.Authorize(false);
        RejectOnline(() => loopback.Authorize(false, engineInternet: true));
        Require(loopback is { Name: "Local", SourceIndex: 1, LoopbackLan: true }, "spawn.ini non-host local seat");
        var online = OnlineSpawn.Parse(lan + "[Tunnel]\nIp=203.0.113.1\nPort=5555\n");
        RejectOnline(() => online.Authorize(false));
        online.Authorize(true);
        RejectOnline(() => OnlineSpawn.Parse(lan.Replace("127.0.0.1", "203.0.113.2")).Authorize(false));
        foreach (string flag in new[] { "Tournament=1", "QuickMatch=Yes", "UIGameMode=YR Ladder", "Ranked=true" })
            RejectOnline(() => OnlineSpawn.Parse(solo + flag + "\n").Authorize(true));
        OnlineSpawn.Parse(solo + "UIGameMode=Unranked\nTournament=0\n").Authorize(false);
        RejectOnline(() => OnlineSpawn.Parse(solo + "IsSpectator=yes\n"));
        RejectOnline(() => OnlineSpawn.Parse(solo + "Name=Duplicate\n"));
        RejectOnline(() => OnlineSpawn.Parse(lan.Replace("SourceIndex=0", "SourceIndex=1")));
        RejectOnline(() => OnlineSpawn.Parse(lan.Replace("Name=Peer", "Name=local")));
        const string defs = "\uFEFF[Settings]\r\nGameExecutableNames=Syringe.exe\r\n" +
            "ExtraCommandLineParams=-i=CnCNet-Spawner.dll gamemd-spawn.exe --args=\"-SPAWN\"\r\n[Other]\r\nPreserve=true\r\n";
        string installed = OnlineProfile.PatchDefinitions(defs);
        Require(installed.Replace("-i=ArenaBridge.dll ", "", StringComparison.Ordinal) == defs, "client launch config preserves bytes");
        RejectOnline(() => OnlineProfile.PatchDefinitions(installed));

        static void RejectOnline(Action action)
        {
            try { action(); }
            catch (InvalidDataException) { return; }
            throw new InvalidOperationException("Online self-test accepted invalid or unauthorized launch settings");
        }
    }

    private static async Task CheckVeraProtocolAsync(string tests)
    {
        var cfg = new ArenaConfig { IntervalFrames = 1, MaxFrames = 30 };
        var round = new Round(1, 7, 9, ["first", "second"]);
        var good = await Run("finish", new("lockstep", 400, null, 1000, false));
        Require(good.Result is { Status: "finished", Winner: "p1" } && good.Frames.SequenceEqual([2, 2]) &&
                good.OrdersByKind[0].GetValueOrDefault("move") == 1 && good.SeenUnitTypes[0] is ["MTNK"] &&
                good.RulesHash == "1111111111111111", $"fake VERA host: order, WAIT, terminal views and RESULT: " +
                $"{good.Result}; {JsonSerializer.Serialize(good.Result.Faults)}; " +
                File.ReadAllText(Path.Combine(tests, "finish", "engine", "round-1.stderr.log")));
        Require(good.TraceFiles is null && !Directory.Exists(Path.Combine(tests, "finish", "trace")),
            "trusted executables in either seat never emit production traces");
        var rejection = await Run("rejected", new("lockstep", 400, null, 1000, false));
        Require(rejection.Result is { Status: "finished", Winner: "p1" }, "engine refusal continues play");
        var bad = await Run("invalid", new("lockstep", 400, null, 1000, false));
        Require(bad.Result is { Status: "invalid" } && bad.Result.Reason.Contains("RESULT"), "reject inconsistent RESULT");
        var wall = await Run("wall", new("lockstep", 400, null, 1000, false));
        Require(wall.Result is { Status: "timeout", Winner: null, Reason: "VERA matchSeconds reached" } &&
            wall.TimingFault == "match_wall" && wall.Decisions == 1,
            $"VERA wall cap stops an otherwise responsive round without awarding a draw: {wall.Result}");
        var score = new Score { Bot = "first" };
        score.Add(wall.Result, 0);
        Require(score.Timeout == 1 && score.Draws == 0 && score.Points == 0, "wall timeout is not scored");

        foreach (string fixture in new[] { "ai-win", "ai-loss", "ai-timeout", "ai-no-proof", "ai-normal", "ai-human",
                     "ai-command-driven", "ai-incomplete", "ai-extra-house", "ai-extra-view", "ai-extra-orders", "ai-bad-phase" })
        {
            var skirmish = await Run(fixture, new("lockstep", 400, null, 1000, false));
            Require(fixture switch
            {
                "ai-win" => skirmish.Result is { Status: "finished", Winner: "p2" } && skirmish.NativeBrutalVerified,
                "ai-loss" => skirmish.Result is { Status: "finished", Winner: "p1" } && skirmish.NativeBrutalVerified,
                "ai-timeout" => skirmish.Result is { Status: "timeout", Winner: null } && skirmish.NativeBrutalVerified,
                _ => skirmish.Result.Status == "invalid" && !skirmish.NativeBrutalVerified,
            }, $"fake VERA skirmish host {fixture}: {skirmish.Result}");
        }

        foreach (string fixture in new[] { "team", "team-bad" })
        {
            var team = await Run(fixture, new("lockstep", 400, null, 1000, false));
            Require(fixture == "team"
                ? team.Result is { Status: "finished", Winner: null, Winners: ["p1", "p3"] } && team.NativeBrutalVerified &&
                  team.OrdersSent.Length == 3
                : team.Result.Status == "invalid",
                $"fake VERA multi-seat host {fixture}: {team.Result}");
        }

        var over = await Run("slow", new("lockstep", 20, null, 1000, false));
        Require(over.Result is { Status: "forfeit" } && over.Result.Faults?["p1"] == "cpu_limit",
                "fake VERA host: measured executable CPU overrun forfeits with a redacted fault");
        var realtime = await Run("realtime", new("realtime", 400, null, 2000, true));
        Require(realtime.Result is { Status: "finished", Winner: "p1" } && realtime.OrdersSent is [0, 0],
                $"fake VERA host: deadline skips a late valid action, without a forfeit ({realtime.Result.Status}: " +
                $"{realtime.Result.Reason}; {JsonSerializer.Serialize(realtime.Result.Faults)}; " +
                File.ReadAllText(Path.Combine(tests, "realtime", "engine", "round-1.stderr.log")) + ")");
        var stall = await Run("platform-stall", new("lockstep", 1000, null, 20, false, 30, 10000, 0));
        Require(stall.Result is { Status: "invalid", Faults: null } && stall.TimingFault == "platform_stall" &&
            stall.PlatformStalls?[0] > 0 && stall.StateHash is not null && stall.OrdersSent is [1, 0],
            "excess stalls invalidate the round after preserving the action and terminal state");

        async Task<RoundObservation> Run(string fixture, TimingSettings timing)
        {
            string host = Environment.ProcessPath!;
            using var vera = new VeraBackend("unused.map", tests, host, null, "headless", timing.Mode, () =>
            {
                var info = VeraBackend.StartInfo(host);
                if (Path.GetFileNameWithoutExtension(host).Equals("dotnet", StringComparison.OrdinalIgnoreCase))
                    info.ArgumentList.Add(typeof(Program).Assembly.Location);
                info.ArgumentList.Add("--self-test-vera-host");
                info.ArgumentList.Add(fixture == "platform-stall" ? "finish" : fixture);
                return info;
            });
            bool ai = fixture.StartsWith("ai-", StringComparison.Ordinal);
            bool multi = fixture.StartsWith("team", StringComparison.Ordinal);
            var settings = ai ? cfg with { Rules = "full", NativeAiSide = 3 } :
                multi ? cfg with { Rules = "full", Lineup = [new("first"), new("second"), new(Round.NativeBot)] } : cfg;
            var pairing = ai ? round with { Bots = ["first", "native-brutal"] } :
                multi ? round with
                {
                    Bots = ["first", "second", Round.NativeBot],
                    Seats = [new("first", 0, 0, 0, false), new("second", 0, 1, 1, false), new(Round.NativeBot, 0, 0, 2, true)],
                } : round;
            var prepared = new Dictionary<string, PreparedBot>();
            foreach (string name in pairing.Bots.Take(pairing.BotSeats(settings)))
                prepared[name] = await PreparedBot.LoadAsync(SelfTestBot.Spec(name == "second" ? "wait-log" : fixture switch
                {
                    "slow" => "cpu-spin", "realtime" or "platform-stall" => "slow-move", _ => "move",
                }), CancellationToken.None);
            var limits = vera.Limits(fixture == "wall" ? settings with { MatchSeconds = 5 } : settings);
            return await Tournament.RunRoundAsync(settings, limits, pairing, prepared, vera, timing,
                Path.Combine(tests, fixture), CancellationToken.None);
        }
    }

    internal static async Task<int> FakeVeraHostAsync(string fixture)
    {
        bool ai = fixture.StartsWith("ai-", StringComparison.Ordinal);
        if (fixture is "team" or "team-bad")
        {
            // Seats p1, p2 driven by bots; p3 is native. p1+p3 share a team and win.
            Console.Write("VIEW 0\nVR1\t0\tplaying\t0\nv\t6\no\t9\t10\t10\tvehicle\tMTNK\t100\t100\nu\t9\t10\t10\na\tmove\t9\t10\t11\nEND\n");
            if (await Console.In.ReadLineAsync() != "BATCH 0 1\tmove\t9\t10\t11") return 2;
            Console.Write("VIEW 1\nVR1\t0\tplaying\t0\nv\t6\nEND\n");
            if (await Console.In.ReadLineAsync() != "WAIT 1") return 2;
            Console.Write("VIEW 0\nVR1\t2\twin\t1\nv\t6\nEND\nVIEW 1\nVR1\t2\tloss\t0\nv\t6\nEND\n");
            string winners = fixture == "team" ? "[\"p1\",\"p3\"]" : "[\"p2\",\"p3\"]";
            Console.Write("RESULT {\"status\":\"finished\",\"winner\":null,\"winners\":" + winners + ",\"reason\":\"VERA victory\",\"frames\":2," +
                          "\"ordersSent\":[1,0,0],\"stateHash\":\"0123456789abcdef\"," +
                          "\"nativeAiProof\":{\"nonPassiveHouses\":3,\"human\":false,\"difficulty\":\"hard\",\"commandDriven\":false}}\n");
            return 0;
        }
        if (!ai && fixture is not ("finish" or "invalid" or "slow" or "realtime" or "rejected" or "wall")) return 2;
        int ack = fixture == "realtime" ? 0 : 1;
        string sdk = fixture is "finish" or "rejected" ? "6" : "5";
        Console.Write($"VIEW 0\nVR1\t0\tplaying\t0\nv\t{sdk}\no\t9\t10\t10\tvehicle\tMTNK\t100\t100\nu\t9\t10\t10\na\tmove\t9\t10\t11\nEND\n");
        string? first = await Console.In.ReadLineAsync();
        if (first != (fixture is "slow" or "realtime" ? "WAIT 0" : $"{(sdk == "6" ? "BATCH" : "ORDER")} 0 1\tmove\t9\t10\t11"))
        {
            Console.Error.WriteLine($"Unexpected first reply: {first}");
            return 2;
        }
        if (ai)
        {
            bool timeout = fixture == "ai-timeout";
            string? aiWinner = timeout ? null : fixture == "ai-loss" ? "p1" : "p2";
            string phase = timeout ? "draw" : fixture is "ai-loss" or "ai-bad-phase" ? "win" : "loss";
            int frames = timeout ? 30 : 2;
            if (fixture == "ai-extra-view") Console.Write("VIEW 1\nVR1\t0\tplaying\t0\nv\t5\nEND\n");
            Console.Write($"VIEW 0\nVR1\t{frames}\t{phase}\t1\nv\t5\nEND\n");
            object? proof = fixture == "ai-no-proof" ? null : new
            {
                nonPassiveHouses = fixture == "ai-extra-house" ? 3 : 2,
                human = fixture == "ai-human",
                difficulty = fixture == "ai-normal" ? "normal" : "hard",
                commandDriven = fixture == "ai-incomplete" ? (bool?)null : fixture == "ai-command-driven",
            };
            Console.WriteLine("RESULT " + JsonSerializer.Serialize(new
            {
                status = timeout ? "timeout" : "finished", winner = aiWinner, reason = "fixture", frames,
                ordersSent = new[] { ack, fixture == "ai-extra-orders" ? 1 : 0 }, stateHash = "0123456789abcdef",
                nativeAiProof = proof,
            }, Program.Json));
            return 0;
        }
        if (fixture == "rejected") Console.Write("REJECT 0 1\n");
        Console.Write("VIEW 1\nVR1\t0\tplaying\t0\nv\t5\no\t7\t9\t9\tbuilding\tGAPOWR\t100\t100\nEND\n");
        if (await Console.In.ReadLineAsync() != "WAIT 1" || fixture == "slow") return 2;
        if (fixture == "wall") { await Console.In.ReadLineAsync(); return 2; }
        Console.Write($"VIEW 0\nVR1\t2\twin\t{ack}\nv\t5\nEND\nVIEW 1\nVR1\t2\tloss\t0\nv\t5\nEND\n");
        string winner = fixture == "invalid" ? "p2" : "p1";
        Console.Write("RESULT {\"status\":\"finished\",\"winner\":\"" + winner + "\",\"reason\":\"VERA victory\",\"frames\":2," +
                      "\"ordersSent\":[" + ack + ",0],\"stateHash\":\"0123456789abcdef\",\"rulesHash\":\"1111111111111111\"}\n");
        return 0;
    }

    private static void CheckMapCatalog()
    {
        var options = new RunOptions("cncnet", "headless", null, null, null, null, null, null, ".",
            new("lockstep", 400, null, 400, false));
        var plot = options.MapDefaults(new() { VeraMap = "pLoT", Rules = "full" });
        Require(plot.Waypoints.SequenceEqual(new[] { 0, 4 }) && plot.Rally.SequenceEqual(new[] { 52, 52 }) &&
                plot.McvRedeploy == true && plot.FogOfWar == false, "legacy map key selects catalog alias on CnCNet");
        var ore = (options with { Engine = "vera", Map = "PLOT-ORE" }).MapDefaults(new() { Rules = "full" });
        Require(MapCatalog.Find("plot-ore")?.Filename == "YiKuaiDiOre.yrm" && ore.Rally.SequenceEqual(new[] { 52, 52 }) &&
            ore.FogOfWar == false && ore.McvRedeploy == false, "plot-ore keeps its former file-based defaults");
        var ice = (options with { Engine = "vera", Map = "ICE" }).MapDefaults(new()
            { Map = "plot", Waypoints = [1, 5], Rally = [62, 78], McvRedeploy = false });
        Require(ice.Waypoints.SequenceEqual(new[] { 1, 5 }) && ice.Rally.SequenceEqual(new[] { 62, 78 }) &&
                ice.McvRedeploy == false && ice.FogOfWar == false, "CLI alias overrides config and preserves explicit coordinates");
        Require(options.MapDefaults(new() { Map = "ice", FogOfWar = true }).FogOfWar == true,
            "explicit fog setting overrides the default");
        Require(MapCatalog.Find("B2")?.Filename == "XTN04T2.MAP" && MapCatalog.Find("./b2") is null &&
                MapCatalog.Find("unknown") is null, "exact, case-insensitive alias lookup");
        Require(MapCatalog.Find("hail-mary")?.Filename == "XHAILMARY.MAP" &&
                MapCatalog.Find("egypt")?.Filename == "TOUROFEGYPT.MAP" &&
                MapCatalog.Find("dune")?.Filename == "PCOFDUNE.MAP", "1v1 official retail map aliases");
        var egypt = (options with { Engine = "vera", Map = "egypt" }).MapDefaults(new() { Rules = "full" });
        Require(egypt.Waypoints.SequenceEqual(new[] { 1, 4 }) && egypt.Rally.SequenceEqual(new[] { 66, 66 }),
            "egypt default 1v1 symmetric starts and rally");
        var fromConfig = options.MapDefaults(new() { Map = "ice", VeraMap = "plot" });
        Require(fromConfig.Waypoints.SequenceEqual(new[] { 0, 6 }) && fromConfig.Rally.SequenceEqual(new[] { 100, 100 }),
            "portable map key precedes legacy VERA key");
        var spawn = Assets.SpawnText(plot, new(1, 1, 1, ["one", "two"]), [1, 2], 0);
        Require(spawn.Contains("FogOfWar=No") && spawn.Contains("MCVRedeploy=Yes") && spawn.Contains("Multi2=4"),
            "plot defaults reach the original engine launch settings");
    }

    private static void CheckMatchInfo()
    {
        var cfg = new ArenaConfig { Rules = "full", GameMode = "yr:navalwar" };
        var selected = StockMode.Resolve(cfg.GameMode);
        var data = JsonSerializer.SerializeToElement(new
        {
            name = "XMP10S4.MAP", width = 72, height = 84, theater = "SNOW", secret = "private-map",
            mode = new
            {
                @namespace = "yr", originalRow = 8, @class = "ManBattle", overrideFile = "MPNavalMD.ini", overrideSha256 = new string('a', 64), includeSha256 = Array.Empty<string>(),
                startingCredits = 10000, unitCount = 0, bases = true, shortGame = true, superWeapons = false,
                mcvRedeploy = false, fogOfWar = false, shroud = true, allyChangeAllowed = false,
                techLevel = 10, buildOffAlly = true, crates = false,
            },
        });
        MatchInfo info = selected.Opening(data, cfg, 2);
        using (var altered = JsonDocument.Parse(data.GetRawText().Replace("\"crates\":false", "\"crates\":true")))
        {
            bool rejected = false;
            try { selected.Opening(altered.RootElement, cfg, 2); }
            catch (InvalidDataException) { rejected = true; }
            Require(rejected, "reject unexpected crates in effective options");
            var withCrates = cfg with { Crates = true };
            selected.Opening(altered.RootElement, withCrates, 2);
            rejected = false;
            try { selected.Opening(data, withCrates, 2); }
            catch (InvalidDataException) { rejected = true; }
            Require(rejected, "reject silently disabled crates in effective options");
        }
        var view = new BotView(0, 0, [9, 10], [], null, [], [], [], [], [], [], MatchInfo: info);
        int size = 1024;
        var bytes = BotSession.EncodeObservation(view, "view-v4", ref size);
        string wire = System.Text.Encoding.UTF8.GetString(bytes.Span);
        Require(wire.StartsWith('{') && wire.Contains("\"matchInfo\"") && wire.Contains("\"navalwar\"") &&
            wire.Contains("\"name\":\"XMP10S4.MAP\"") &&
            !wire.Contains("private-map") && !wire.Contains("MPNavalMD.ini"), "public match info projection");
        Require(!System.Text.Encoding.UTF8.GetString(BotSession.EncodeObservation(
            view with { MatchInfo = null }, null, ref size).Span).Contains("matchInfo"), "legacy JSON shape");
        // Boundary vectors cover inline, partial, full and maximum length frames.
        foreach (int length in new[] { 2048, 2049, 4096, BotProtocol.ObservationBytes })
        {
            byte[] body = Encoding.ASCII.GetBytes("{" + new string('x', length - 2) + "}\n");
            Require(BotSession.FrameObservation(body, false).Span.SequenceEqual(body), "legacy wire unchanged");
            var framed = BotSession.FrameObservation(body, true);
            if (length == 2048)
            {
                Require(framed.Span.SequenceEqual(body), "inline boundary");
                continue;
            }
            var parts = Encoding.ASCII.GetString(framed.Span).Split('\n');
            int count = (length + 2047) / 2048;
            string digest = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(body.AsSpan(0, length))).ToLowerInvariant();
            Require(parts.Length == count + 2 && parts[^1] == "" && parts[0] == $"OBS1 {length} {count} {digest}",
                "chunk byte and part declarations");
            for (int i = 0; i < count; i++)
                Require(parts[i+1] == $"PART1 {i} " + Encoding.ASCII.GetString(body, i * 2048, Math.Min(2048, length-i*2048)),
                    "contiguous full and final observation parts");
        }
        var cache = new PublicRuleCache();
        PublicTypeRule rule = new("PWR", "allowed", 500, 300, TechLevel: 1, StartingUnit: false);
        var stock = BotProtocol.StockTypes.Select(code => code == "MTNK"
            ? rule with { Code = code, TechLevel = 11, Access = "banned" }
            : rule with { Code = code }).Append(rule).OrderBy(r => r.Code, StringComparer.Ordinal).ToArray();
        foreach (var invalid in new[] { new[] { rule }, stock.Select(r => r with { Access = "allowed" }).ToArray() })
        {
            try { cache.Advance(info, 0, ["PWR"], invalid, 0); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Accepted missing or contradictory public technology");
        }
        cache.Advance(info, 0, ["PWR"], stock, 0);
        Require(cache.Update is { Revision: 1, BaseRevision: null }, "public rule opening");
        Require(cache.ForDelivery() == cache.Update, "deliver initial rules");
        cache.Dispatched();
        cache.Advance(info, 16, ["PWR"], []);
        Require(cache.Update is null, "unchanged rules stay cached");
        foreach (var rows in new PublicTypeRule[][] { [], [rule], [rule with { Code = "PRIVATE" }] })
        {
            try { cache.Advance(info, 32, ["FACT"], rows, 0); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Accepted inconsistent public rules");
        }
        cache.Advance(info, 32, ["FACT"], [rule with { Code = "FACT" }], 0);
        Require(cache.Update is { Revision: 2, BaseRevision: 1, EffectiveFrame: 32 }, "seat-local rule delta");
        Require(cache.ForDelivery() is { BaseRevision: 1 }, "delta for current client");
        // Two skipped dispatches, then a quiet frame must still send a full snapshot.
        cache.Advance(info, 48, [], [], 1);
        Require(cache.Update is { Revision: 3, TypeRules.Length: 0, StockPrerequisitesMet: ["ADOG"] },
            "prerequisites change without new offers");
        cache.Advance(info, 64, [], []);
        Require(cache.Update is null && cache.ForDelivery() is { Revision: 3, EffectiveFrame: 64,
            BaseRevision: null, StockPrerequisitesMet: ["ADOG"] } recovered &&
            recovered.TypeRules.Select(r => r.Code).SequenceEqual(stock.Select(r => r.Code).Append("FACT")),
            "recover a skipped type and prerequisite delta even on a quiet frame");
        cache.Dispatched();
        Require(cache.ForDelivery() is null, "do not repeat recovered snapshot");
        cache.Advance(info, 80, [], [], 0);
        Require(cache.ForDelivery() is { BaseRevision: 3 }, "resume incremental delivery");
        Require(cache.Update is { Revision: 4, StockPrerequisitesMet.Length: 0 }, "prerequisite lost");
        var changed = info with { CurrentOptions = info.CurrentOptions with { McvRedeploy = !info.CurrentOptions.McvRedeploy } };
        cache.Advance(changed, 96, [], []);
        Require(cache.ForDelivery() is { Revision: 5, EffectiveFrame: 96, BaseRevision: null } current &&
            current.InitialOptions == info.InitialOptions && current.CurrentOptions == changed.CurrentOptions,
            "recover directly on a new option change without altering initial options");
        cache.Dispatched();
        foreach (var other in new[] {
            changed with { Mode = changed.Mode with { Id = "future" } },
            changed with { Map = changed.Map with { Width = changed.Map.Width + 1 } },
            changed with { CompetitorSeats = changed.CompetitorSeats + 1 },
            changed with { InitialOptions = changed.CurrentOptions },
        })
        {
            try { cache.Advance(other, 112, [], []); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Accepted a different match in a live rule cache");
        }
        var active = changed with { Role = "defender", ObjectiveState = "available",
            Objectives = [new("stage", "hold", 1, "active", "arena", DeadlineFrame: 256)] };
        cache.Advance(active, 112, [], []);
        Require(cache.ForDelivery() is { Revision: 6, BaseRevision: 5, Role: "defender", TypeRules.Length: 0 },
            "rejected match cannot consume a frame or revision");
        cache.Dispatched();
        cache.Advance(active with { Objectives = [active.Objectives[0] with { }] }, 128, [], []);
        Require(cache.ForDelivery() is null, "equivalent objective arrays stay cached");
        cache.Advance(active with { Objectives = [active.Objectives[0] with { DeadlineFrame = 512 }] }, 144, [], []);
        Require(cache.ForDelivery() is { Revision: 7, BaseRevision: 6, Objectives: [{ DeadlineFrame: 512 }] },
            "objective-only change advances the seat revision");
        try { StockMode.Resolve("yr:duel").Opening(data, cfg, 2); }
        catch (InvalidDataException) { return; }
        throw new InvalidOperationException("Accepted wrong stock row with same mode class");
    }

    private static void CheckMultiSeat()
    {
        var sparse = new MapSeats(2, [2, 6]);
        var practice = new ArenaConfig { Rules = "full", Lineup = [new("native-vera"), new("alpha")] };
        var adaptive = MatchPlan.Create(practice, new() { ["alpha"] = "alpha.cpp-artifact" },
            Directory.GetCurrentDirectory(), null).ResolveSeats(sparse);
        Require(practice.Adaptive && adaptive.Rounds[0].Bots is ["alpha", "native-vera"] &&
            adaptive.Rounds[0].ExpectedNativeDifficulty(practice) == "vera", "adaptive seat projection");
        var duel = practice with { Lineup = null, NativeAiSide = 2, NativeAiDifficulty = "Vera" };
        var duelPlan = MatchPlan.Create(duel, new() { ["alpha"] = "alpha.cpp-artifact" },
            Directory.GetCurrentDirectory(), null);
        Require(duel.Adaptive && duelPlan.Rounds[0].ExpectedNativeDifficulty(duel) == "vera",
            "adaptive nativeAiSide projection");
        var mixedRoom = practice with { Players = JsonSerializer.SerializeToElement(3), Fill = "native-brutal", GameMode = "ra2:battle" };
        var mixedAi = MatchPlan.Create(mixedRoom, new() { ["alpha"] = "alpha.cpp-artifact" },
            Directory.GetCurrentDirectory(), null).ResolveSeats(new MapSeats(3, [0, 1, 2]));
        Require(mixedAi.Rounds.Single().ExpectedNativeDifficulty(mixedRoom) == "mixed", "mixed native AI");
        RejectSeats(practice with { GameMode = "ra2:battle", Lineup = [new("alpha"), new("native-vera", Side: 9)] },
            sparse, "lineup side");
        var practiceRun = RunOptions.Parse(new(["--out", "unused"]), practice);
        practiceRun.ValidateCppRun(adaptive, false, false);
        var rankedPractice = practiceRun with { RankedCpp = true };
        Require(!rankedPractice.IsRanked(adaptive), "adaptive practice cannot rank");
        bool refused = false;
        try { rankedPractice.ValidateCppRun(adaptive, false, false); }
        catch (ArgumentException ex) when (ex.Message.Contains("native-vera")) { refused = true; }
        Require(refused, "reject ranked adaptive practice");
        var auto = new ArenaConfig { Rules = "full", Lineup = [new("alpha"), new("native-brutal")] };
        RejectSeats(auto with { Lineup = [new("alpha", Waypoint: 1), new("native-brutal")] }, sparse, "not a map start");
        var scheduled = MatchPlan.Create(auto, new() { ["alpha"] = "alpha.cpp-artifact" },
            Directory.GetCurrentDirectory(), null).ResolveSeats(sparse);
        Require(scheduled.Rounds.Single().Seats!.Select(s => s.Waypoint).SequenceEqual([2, 6]), "sparse map starts");
        Require(StockMode.Resolve("yr:navalwar").OriginalRow == 8 && StockMode.Resolve("yr:duel").OriginalRow == 6,
            "stock rows must not use external list indexes");
        var plot = new MapSeats(8, [0, 1, 2, 3, 4, 5, 6, 7]);
        var bots = new Dictionary<string, string> { ["alpha"] = "alpha.cpp-artifact", ["rush"] = "rush.cpp-artifact" };
        var cfg = JsonSerializer.Deserialize<ArenaConfig>("""
            {"rules":"full","players":"max","fill":"alpha","repeats":2,
             "lineup":[{"bot":"native-brutal","team":1},{"bot":"rush","team":0,"waypoint":3}]}
            """, Program.Json)!;
        foreach (var size in new[] { 3, 5 })
        {
            var room = cfg with { GameMode = "yr:battle", Lineup = null,
                FixedAi = [new(2, 3, Team: 1, Difficulty: "easy")] };
            var map = new MapSeats(size, Enumerable.Range(0, size).ToArray());
            var fixedPlan = MatchPlan.Create(room, bots, Directory.GetCurrentDirectory(), null).ResolveSeats(map);
            Require(fixedPlan.Rounds.All(round => round.CompetitorSeats(room) == size - 1 &&
                round.BotSeats(room) == size - 1 && round.Seats![^1] is
                    { Native: true, Waypoint: 1, Team: 1, Side: 3, Difficulty: "easy" }) &&
                fixedPlan.Rounds[0].Seats![0].Waypoint != fixedPlan.Rounds[1].Seats![0].Waypoint,
                "fixed AI occupies one catalog slot and is excluded from rotation");
            RejectSeats(room with { FixedAi = [new(0, 3)] }, map, "slot 1..8");
            RejectSeats(room with { FixedAi = [new(8, 3)] }, map, "not a map start");
            RejectSeats(room with { Lineup = [new("alpha", Waypoint: 1)] }, map, "distinct");
            RejectSeats(room with { Players = JsonSerializer.SerializeToElement(size) }, map, "at most");
            RejectSeats(room with { GameMode = null }, map, "explicit gameMode");
        }
        RejectSeats(cfg with { GameMode = "yr:teamgame", Lineup = null }, plot, "team for every seat");
        RejectSeats(cfg with { GameMode = "yr:freeforall", Lineup = null, Teams = 2 }, plot, "prohibits teams");
        var ffa = MatchPlan.Create(cfg, bots, Directory.GetCurrentDirectory(), null).ResolveSeats(plot);
        var first = ffa.Rounds[0];
        Require(ffa.Rounds.Length == 2 && first.Bots is ["rush", "alpha", "alpha", "alpha", "alpha", "alpha", "alpha", "native-brutal"] &&
            first.BotSeats(ffa.Settings) == 7 && first.NativeSeats(ffa.Settings) == 1 &&
            first.Seats![0].Waypoint == 3 && first.Seats.Select(s => s.Waypoint).Distinct().Count() == 8 &&
            first.Seats.Select(s => s.Name).Distinct().Count() == 8 && first.Seats[1].Name == "alpha-1" &&
            first.Seats[7] is { Native: true, Team: 1 } &&
            ffa.Rounds[1].Seats![1].Waypoint != first.Seats[1].Waypoint,
            "players:max fills the map, repeats bots, keeps fixed starts and native seats last, rotates starts");
        var teams = MatchPlan.Create(new ArenaConfig { Rules = "full", Players = JsonSerializer.SerializeToElement(4), Teams = 2 },
            new() { ["alpha"] = "alpha.cpp-artifact" }, Directory.GetCurrentDirectory(), "1").ResolveSeats(plot);
        Require(teams.Rounds is [{ } r] && r.Matchup() == "alpha+alpha vs alpha+alpha" && r.Team(0) == 0 && r.Team(1) == 1,
            "teams split the fill round-robin and --round applies after seats resolve");
        RejectSeats(new ArenaConfig { Rules = "full", Players = JsonSerializer.SerializeToElement(5) }, new MapSeats(4, [0, 1, 2, 3]), "at most 4");
        RejectSeats(new ArenaConfig { Rules = "tactical", Lineup = [new("alpha"), new("native-brutal")] }, plot, "rules: full");
        RejectSeats(new ArenaConfig { Rules = "full", Lineup = [new("alpha", Team: 2), new("alpha", Team: 2)] }, plot, "same team");

        var outcome = new Outcome("finished", null, "VERA victory", Winners: ["p1", "p3"]);
        var winner = new Score { Bot = "a" };
        var loser = new Score { Bot = "b" };
        winner.Add(outcome, 2);
        loser.Add(outcome, 1);
        Require(winner is { Wins: 1, Points: 3 } && loser is { Losses: 1, Points: 0, Draws: 0 }, "team victory credits every winning seat");

        static void RejectSeats(ArenaConfig cfg, MapSeats map, string message)
        {
            try { _ = MatchPlan.Create(cfg, new() { ["alpha"] = "alpha.cpp-artifact" }, Directory.GetCurrentDirectory(), null).ResolveSeats(map); }
            catch (ArgumentException ex) when (ex.Message.Contains(message, StringComparison.Ordinal)) { return; }
            throw new InvalidOperationException("Self-test accepted an invalid multi-seat setup: " + message);
        }
    }

    private static void CheckMatchLimits()
    {
        var full = new ArenaConfig { Rules = "full" };
        var metadata = new Dictionary<string, object?>();
        const string commit = "0123456789abcdef0123456789abcdef01234567";
        VeraBackend.RecordHostVersion(metadata, $"host (VR1 v6; vera=0.5.0 upstream={commit} patch=test; replay=7; startup=6)");
        Require(Equals(metadata["veraSubtreeCommit"], commit) && Equals(metadata["veraPatch"], "test")
            && Equals(metadata["veraReplayVersion"], 7) && Equals(metadata["veraStartupVersion"], 6),
            "host provenance and independent format versions");
        VeraBackend.RecordHostVersion(metadata, "host (VR1 v6)");
        Require(metadata["veraSubtreeCommit"] is null, "legacy host has no reported baseline");
        using var vera = new VeraBackend("", "", "", null, "headless", "lockstep");
        using var yr = new CncnetBackend("headless", "", "", "");
        Require(vera.Limits(full with { GameSpeed = 0 }) == new MatchLimits(10, 27000, 1845, 45, null),
            "VERA full default uses the host replay clock, not gameSpeed");
        Require(vera.Limits(new()).MaxFrames == 4500 && yr.Limits(new()).MaxFrames == 4500,
            "tactical frame cap stays short");
        var ladder = full with { MaxFrames = 60000 };
        var clock = CompetitionLimits.Clock;
        Require(vera.Limits(ladder, clock, 0).MatchSeconds == 4045 &&
            vera.Limits(ladder, clock, 1).MatchSeconds == 4409 &&
            vera.Limits(ladder, clock, 2).MatchSeconds == 7439 &&
            vera.Limits(ladder with { MaxFrames = 60001 }, clock, 2).MatchSeconds == 7440 &&
            vera.Limits(ladder with { MaxFrames = 108000 }, clock, 2).MatchSeconds == 13305,
            "allow each sequential external seat, its reserve, and the engine");
        Require(TimingSettings.VeraReplaySeconds(4500) == 600 &&
            TimingSettings.VeraReplaySeconds(22434) == 1043 &&
            TimingSettings.VeraReplaySeconds(60000) == 2712 &&
            TimingSettings.VeraReplaySeconds(108000) == 4845,
            "review and verification have their own deadline based on played frames");
        Require(vera.Limits(ladder with { MatchSeconds = 9 }, clock, 2).MatchSeconds == 9 &&
            vera.Limits(ladder, clock with { Mode = "realtime" }, 2).MatchSeconds == 4045 &&
            vera.Limits(ladder, clock with { NoCpuLimit = true }, 2).MatchSeconds == 4045 &&
            yr.Limits(ladder, clock, 2) == yr.Limits(ladder),
            "leave explicit wall limits, realtime and CnCNet unchanged");

        int[] network = [60, 45, 30, 20, 15, 12, 10], skirmish = [60, 60, 30, 20, 15, 12, 10];
        for (int speed = 0; speed < network.Length; speed++)
        {
            Require(yr.Limits(full with { GameSpeed = speed }) == new MatchLimits(10, 600 * network[speed], 945, network[speed], speed),
                $"native multiplayer speed {speed}");
            Require(yr.Limits(full with { GameSpeed = speed, NativeAiSide = 3, MaxGameMinutes = 12 }) ==
                new MatchLimits(12, 720 * skirmish[speed], 1125, skirmish[speed], speed), $"native skirmish speed {speed}");
        }

        var both = JsonSerializer.Deserialize<ArenaConfig>("""{"rules":"full","maxGameMinutes":25,"maxFrames":900}""", Program.Json)!;
        Require(vera.Limits(both) is { MaxFrames: 900, MaxGameMinutes: 25 } && yr.Limits(both).MatchSeconds == 113 &&
            yr.Limits(both with { MatchSeconds = 90 }).MatchSeconds == 90, "explicit caps override defaults and minutes");
        var paths = new Dictionary<string, string> { ["alpha"] = "alpha.cpp-artifact", ["beta"] = "beta.cpp-artifact" };
        var longPlan = MatchPlan.Create(full with { MaxGameMinutes = 60, GameSpeed = 0 }, paths, Directory.GetCurrentDirectory(), null);
        Require(yr.Limits(longPlan.Settings).MaxFrames == 216000 && vera.Limits(longPlan.Settings).MatchSeconds > 3600,
            "long configuration exceeds the previous bounds");
        RejectLimits(full with { MaxGameMinutes = 0 }, "maxGameMinutes");
        RejectLimits(full with { MaxGameMinutes = 61, MaxFrames = 900 }, "maxGameMinutes");
        RejectLimits(full with { MaxFrames = 216001 }, "maxFrames");
        RejectLimits(full with { MatchSeconds = 28801 }, "matchSeconds");
        RejectLimits(full with { GameSpeed = 7 }, "gameSpeed");

        void RejectLimits(ArenaConfig cfg, string field)
        {
            try { _ = MatchPlan.Create(cfg, paths, Directory.GetCurrentDirectory(), null); }
            catch (ArgumentException ex) when (ex.Message.StartsWith(field + " ", StringComparison.Ordinal)) { return; }
            throw new InvalidOperationException("Self-test accepted out-of-range " + field);
        }
    }

    private static void CheckGameDir(string tests)
    {
        const string arenaEnv = "RA_ARENA_GAME_DIR";
        const string veraEnv = "RA2_DIR";
        string? oldArena = Environment.GetEnvironmentVariable(arenaEnv);
        string? oldVera = Environment.GetEnvironmentVariable(veraEnv);
        string config = Path.Combine(tests, "arena.local.json");

        string CreateGame(string name)
        {
            string directory = Directory.CreateDirectory(Path.Combine(tests, name)).FullName;
            File.WriteAllText(Path.Combine(directory, "gamemd.exe"), "fake game");
            File.WriteAllText(Path.Combine(directory, "ra2md.mix"), "fake archive");
            return directory;
        }

        void RejectDirectory(string? cli, params string[] fragments)
        {
            try { GameDir.Resolve(cli, tests); }
            catch (ArgumentException ex)
            {
                Require(fragments.All(f => ex.Message.Contains(f, StringComparison.Ordinal)),
                        "game directory error explains the problem");
                return;
            }
            throw new InvalidOperationException("Self-test accepted a missing or invalid game directory");
        }

        try
        {
            Environment.SetEnvironmentVariable(arenaEnv, null);
            Environment.SetEnvironmentVariable(veraEnv, null);
            RejectDirectory(null, "--game DIR", arenaEnv, veraEnv, "arena.local.json");

            string fileGame = CreateGame("file-game");
            string veraGame = CreateGame("vera-game");
            string arenaGame = CreateGame("arena-game");
            string cliGame = CreateGame("cli-game");
            File.WriteAllText(config, """{"gameDir":"file-game"}""");
            Require(GameDir.Resolve(null, tests) == fileGame, "local game config resolves to a full path");
            Environment.SetEnvironmentVariable(veraEnv, veraGame);
            Require(GameDir.Resolve(null, tests) == veraGame, "RA2_DIR overrides local game config");
            Environment.SetEnvironmentVariable(arenaEnv, arenaGame);
            Require(GameDir.Resolve(null, tests) == arenaGame, "RA_ARENA_GAME_DIR overrides RA2_DIR");
            Require(GameDir.Resolve("cli-game", tests) == cliGame, "--game overrides both environment variables");
            RejectDirectory("missing-game", "does not exist", "missing-game");
            string incomplete = CreateGame("incomplete-game");
            File.Delete(Path.Combine(incomplete, "ra2md.mix"));
            RejectDirectory(incomplete, "must contain gamemd.exe and ra2md.mix");

            Environment.SetEnvironmentVariable(arenaEnv, null);
            Environment.SetEnvironmentVariable(veraEnv, null);
            File.WriteAllText(config, """{"gameDir":"file-game","extra":true}""");
            try { GameDir.Resolve(null, tests); }
            catch (JsonException ex)
            {
                Require(ex.Message.Contains("arena.local.json", StringComparison.Ordinal),
                        "invalid config error identifies the file");
                return;
            }
            throw new InvalidOperationException("Self-test accepted an unknown game config member");
        }
        finally
        {
            Environment.SetEnvironmentVariable(arenaEnv, oldArena);
            Environment.SetEnvironmentVariable(veraEnv, oldVera);
        }
    }


    private static async Task CheckUpstreamRejectsBadArchive(string tests)
    {
        string archives = Path.Combine(tests, "archives");
        string output = Path.Combine(tests, "upstream");
        Directory.CreateDirectory(archives);
        File.WriteAllText(Path.Combine(archives, "spawner.zip"), "not the pinned release");
        try
        {
            await Upstream.ProvisionAsync(output, archives);
        }
        catch (InvalidDataException)
        {
            Require(!Directory.Exists(output), "unverified upstream files must not be published");
            return;
        }
        throw new InvalidOperationException("Self-test accepted an unverified upstream archive");
    }

    private static void CheckSeatAssets(string tests, MapInput map, MatchPlan plan)
    {
        const string marker = ".ra-arena-runtime.json";
        string source = Path.Combine(tests, "runtime");
        Directory.CreateDirectory(source);
        Require(!Assets.HasRuntimeMarker(source), "unmarked runtime is not staged");
        File.WriteAllText(Path.Combine(source, Assets.LegacyMarker), "{\"format\":1}\n");
        Require(Assets.HasRuntimeMarker(source), "runtime with only the legacy marker is recognized");
        string archive = Path.Combine(source, "ra2.mix");
        string rules = Path.Combine(source, "rulesmd.ini");
        string bridge = Path.Combine(tests, "ArenaBridge.dll");
        File.WriteAllText(archive, "fake archive");
        File.WriteAllText(rules, "fake rules");
        File.WriteAllText(bridge, "fake bridge");
        File.WriteAllText(Path.Combine(source, "spawn.ini"), "do not copy");
        string[] seats = [Path.Combine(tests, "p1"), Path.Combine(tests, "p2")];
        Assets.ProvisionSeats(source, bridge, seats);
        foreach (var seat in seats)
        {
            Require(Assets.HasRuntimeMarker(seat) && File.Exists(Path.Combine(seat, marker)) &&
                    !File.Exists(Path.Combine(seat, Assets.LegacyMarker)), "seat uses only the new runtime marker");
            Require(File.ReadAllText(Path.Combine(seat, "ra2.mix")) == "fake archive", "seat sees archive");
            Require(!File.Exists(Path.Combine(seat, "spawn.ini")), "stale spawn config is not copied");
        }
        File.WriteAllText(bridge, "rebuilt");
        File.WriteAllText(rules, "updated");
        foreach (var seat in seats)
        {
            Require(File.ReadAllText(Path.Combine(seat, "arenabridge.dll")) == "fake bridge", "run pins bridge");
            Require(File.ReadAllText(Path.Combine(seat, "rulesmd.ini")) == "fake rules", "run pins rules");
        }
        if (Assets.TryHardLink(archive, Path.Combine(tests, "link-probe")))
        {
            File.WriteAllText(archive, "hard-link test");
            Require(seats.All(s => File.ReadAllText(Path.Combine(s, "ra2.mix")) == "hard-link test"),
                    "both seats hard-link the staged archive");
            File.WriteAllText(Path.Combine(seats[0], "arenabridge.dll"), "shared bridge snapshot");
            Require(File.ReadAllText(Path.Combine(seats[1], "arenabridge.dll")) == "shared bridge snapshot",
                    "seats share one bridge snapshot");
        }
        for (int i = 0; i < seats.Length; i++)
            Assets.PrepareSeat(seats[i], map, plan.Settings, plan.Rounds[0], [31000, 31001], i);
        File.WriteAllText(Path.Combine(seats[0], "ra2md.ini"), "p1 only");
        Require(File.ReadAllText(Path.Combine(seats[1], "ra2md.ini")) != "p1 only" &&
                File.ReadAllText(Path.Combine(seats[0], "spawn.ini")).Contains("\r\nPort=31000\r\n", StringComparison.Ordinal) &&
                File.ReadAllText(Path.Combine(seats[1], "spawn.ini")).Contains("\r\nPort=31001\r\n", StringComparison.Ordinal) &&
                File.ReadAllText(Path.Combine(source, "spawn.ini")) == "do not copy",
                "seat settings and spawn files remain private");
    }


    private static NativeView Parse(string value) => NativeView.Parse(Encoding.ASCII.GetBytes(value));

    private static void Reject(string raw)
    {
        try { Parse(raw); }
        catch (InvalidDataException) { return; }
        throw new InvalidOperationException("Self-test did not reject a malformed or unsafe native field");
    }

    private static void RejectVera(string text, bool terrainGems)
    {
        try { NativeView.ParseVera(text, terrainGems); }
        catch (InvalidDataException) { return; }
        throw new InvalidOperationException("Self-test did not reject a malformed or unnegotiated VERA field");
    }

    private static void Require(bool ok, string message)
    {
        if (!ok) throw new InvalidOperationException($"Self-test failed: {message}");
    }
}
