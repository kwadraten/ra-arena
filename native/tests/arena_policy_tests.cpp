// Catch2 v3 tests for native/arena_policy.h - the pure order-policy layer of
// the RA Arena YR 1.001 bridge.
//
// Every expectation below is derived from the arena rules of play, not from
// the implementation under test:
//
//   1. Plain attack only ever hits a visible, confirmed enemy.
//   2. Force attack additionally reaches neutral and own things, but never a
//      frozen own target (no self-freeze, 禁自冷冻) and never an own building
//      that is already being torn down (no fake-sell shielding, 假卖).
//   3. Infiltration is spy-on-enemy-spyable-building, full stop. Own, allied,
//      neutral and unknown spyable buildings all bounce the spy (no
//      self-theft, 禁自偷).
//   4. Capture is engineer-on-capturable-enemy-or-neutral-building; repair is
//      engineer-on-own-damaged-building-not-under-sell.
//   5. A sale command requires an owned, sellable, not-already-selling
//      building.
//   6. Wire coordinates are legal exactly in [0, 511]; a deployer needs its
//      full 3x3 foundation legal, so deployment is refused on the map edge
//      (地图边缘), and the usability callback must never run for illegal
//      wire coordinates.
//   7. Unknown ownership (未知归属) is nobody's enemy: every action refuses it.
//   8. Orders in flight (订单路上易主) are re-answered from freshly gathered
//      facts - the policy is a pure function, so a target that changed house
//      mid-flight flips its verdict on the re-check.
//   9. ParseUnsigned is strict ASCII decimal: no signs, no whitespace, no
//      digit-lookalikes; values above `max` fail (overflow-safe for any max)
//      and a rejected parse never touches the output variable.
//
// What these tests do NOT cover: any raw YR hook, engine struct, OutList event
// or runtime address. The TargetFacts fed in here stand in for what the bridge
// gathers from the game; verifying that gathering is a separate, in-game task
// (see the "runtime verification owed" notes scattered below).

#include <catch2/catch_test_macros.hpp>

#include <cstdint>
#include <limits>
#include <set>
#include <string>
#include <utility>

#include "arena_policy.h"
#include "arena_mailbox.h"

namespace ap = arena::policy;

TEST_CASE("extended actions require every anti-abuse gate")
{
	for (unsigned bits = 0; bits < 16; ++bits)
	{
		CHECK(ap::AllowsDetonate(bits & 1, bits & 2, bits & 4, bits & 8) == (bits == 15));
		CHECK(ap::AllowsChronoDestination(bits & 1, bits & 2, bits & 4, bits & 8) == (bits == 14));
	}
	for (unsigned bits = 0; bits < 8; ++bits)
		CHECK(ap::AllowsWallSale(bits & 1, bits & 2, bits & 4) == (bits == 7));
	for (auto r : {ap::Relation::Own, ap::Relation::Ally, ap::Relation::Enemy, ap::Relation::Neutral, ap::Relation::Unknown})
	{
		for (unsigned bits = 0; bits < 32; ++bits)
			CHECK(ap::AllowsC4(r, bits & 1, bits & 2, bits & 4, bits & 8, bits & 16) == (r == ap::Relation::Enemy && bits == 31));
		for (unsigned bits = 0; bits < 16; ++bits)
			CHECK(ap::AllowsGarrison(r, bits & 1, bits & 2, bits & 4, bits & 8) ==
				((r == ap::Relation::Own || r == ap::Relation::Neutral) && bits == 13));
	}
}

TEST_CASE("native mailbox validates the whole batch before dispatch")
{
	using namespace arena::mailbox;
	Order orders[MaxOrders]{};
	auto parse = [&](std::string text, uint64_t prior = 0) { return Parse(text.data(), text.size(), orders, prior); };
	std::string batch;
	for (int seq = 1; seq <= MaxOrders; ++seq) batch += std::to_string(seq) + "\tstop\t1\t0\t0\n";
	CHECK(parse(batch) == MaxOrders);
	CHECK(orders[0].seq == 1);
	CHECK(orders[MaxOrders - 1].seq == MaxOrders);
	CHECK(parse(batch + "129\tstop\t1\t0\t0\n") == 0);
	CHECK(parse(batch, 1) == 0);
	CHECK(parse("2\tstop\t1\t0\t0\n2\tguard\t2\t0\t0\n") == 0);
	CHECK(parse("2\tstop\t1\t0\t0\n1\tguard\t2\t0\t0\n") == 0);
	CHECK(parse("2\tstop\t1\t0\t0\n3\tguard\t2\t0\t0") == 0);
	CHECK(parse("2\tstop\t1\t0\t0\t1\n") == 0);
	CHECK(parse("2\tstop\t1\t0\t2147483648\n") == 0);
	CHECK(parse("2\tsuperweapon:NukeSpecial\t0\t10\t20\r\n", 1) == 1);
	CHECK(parse("2\tsuperweapon:ChronoSphereSpecial\t0\t10\t20\n3\tsuperweapon:ChronoWarpSpecial\t0\t11\t20\n", 1) == 0);
}

namespace
{
	constexpr ap::Relation kRelations[] = {
		ap::Relation::Own,
		ap::Relation::Ally,
		ap::Relation::Enemy,
		ap::Relation::Neutral,
		ap::Relation::Unknown,
	};
	constexpr ap::Role kRoles[] = {
		ap::Role::Combat,
		ap::Role::Engineer,
		ap::Role::Spy,
		ap::Role::Other,
	};
	constexpr ap::TargetAction kActions[] = {
		ap::TargetAction::Attack,
		ap::TargetAction::ForceAttack,
		ap::TargetAction::Capture,
		ap::TargetAction::Repair,
		ap::TargetAction::Infiltrate,
		ap::TargetAction::Disguise,
	};

	// Builds a fact set from a relation plus a bit pack:
	//   bit0 visible, bit1 building, bit2 infantry, bit3 capturable,
	//   bit4 spyable, bit5 damaged, bit6 selling.
	constexpr ap::TargetFacts Facts(ap::Relation relation, unsigned bits)
	{
		return ap::TargetFacts{
			.relation = relation,
			.visible = (bits & 0x01u) != 0,
			.building = (bits & 0x02u) != 0,
			.infantry = (bits & 0x04u) != 0,
			.capturable = (bits & 0x08u) != 0,
			.spyable = (bits & 0x10u) != 0,
			.damaged = (bits & 0x20u) != 0,
			.selling = (bits & 0x40u) != 0,
		};
	}

	// The rule table restated independently from the arena rules. The
	// exhaustive sweep at the bottom compares the implementation against this
	// restatement over every combination of inputs.
	constexpr bool ExpectedAllow(ap::TargetAction action, ap::Role role, const ap::TargetFacts& t, bool temporal)
	{
		// Nothing may be ordered against an invisible target.
		if (!t.visible)
			return false;
		switch (action)
		{
		case ap::TargetAction::Attack:
			// Plain fire: combat units only, confirmed enemies only.
			return role == ap::Role::Combat && t.relation == ap::Relation::Enemy;
		case ap::TargetAction::ForceAttack:
			// Forced fire: combat units only. Enemies and neutrals are always
			// fair game; own things only while not frozen and while not an
			// own building already under sell. Allies and unknowns stay
			// protected even from force fire.
			if (role != ap::Role::Combat)
				return false;
			if (t.relation == ap::Relation::Enemy || t.relation == ap::Relation::Neutral)
				return true;
			return t.relation == ap::Relation::Own && !temporal && !(t.building && t.selling);
		case ap::TargetAction::Capture:
			// Engineers take capturable enemy or neutral buildings.
			return role == ap::Role::Engineer && t.building && t.capturable
				&& (t.relation == ap::Relation::Enemy || t.relation == ap::Relation::Neutral);
		case ap::TargetAction::Repair:
			// Engineers fix own damaged buildings, never mid-sell.
			return role == ap::Role::Engineer && t.relation == ap::Relation::Own
				&& t.building && t.damaged && !t.selling;
		case ap::TargetAction::Infiltrate:
			// Spies enter enemy spyable buildings only.
			return t.building && t.relation == ap::Relation::Enemy
				&& role == ap::Role::Spy && t.spyable;
		case ap::TargetAction::Disguise:
			// Spies copy enemy infantry.
			return role == ap::Role::Spy && t.relation == ap::Relation::Enemy && t.infantry;
		}
		return false;
	}

	// Counting usability probe for the move tests. Also records whether it was
	// ever called with coordinates outside the wire grid - the policy must
	// never let the callback see an illegal coordinate.
	struct CellProbe
	{
		std::set<std::pair<int, int>> blocked; // cells that report "not usable"
		int calls = 0;
		bool sawOffGrid = false;

		bool operator()(int x, int y)
		{
			++calls;
			if (!ap::InWireBounds(x, y))
				sawOffGrid = true;
			return blocked.find({x, y}) == blocked.end();
		}
	};
}

// ---------------------------------------------------------------------------
// Compile-time spot checks: the policy must be usable in constant
// expressions, since static facts are resolved at build time where possible.
// ---------------------------------------------------------------------------
static_assert(ap::AllowsInfiltrationEffect(ap::Relation::Own, true, true) == false,
	"no self-infiltration, not even for a real spy");
static_assert(ap::AllowsTemporalEffect(ap::Relation::Own) == false, "no self-freeze");
static_assert(ap::AllowsTemporalEffect(ap::Relation::Neutral) == true, "freezing neutrals is legal");
static_assert(ap::AllowsForceGround(ap::Role::Combat, true, true) == false,
	"no force ground fire while temporal");
static_assert(ap::AllowsSale(false, false, false) == false, "cannot sell what is not owned");
static_assert(ap::InWireBounds(0, 0) && ap::InWireBounds(511, 511),
	"wire grid is 0..511 inclusive");
static_assert(ap::AllowsMove(4, 4, false, [](int, int) { return true; }),
	"plain move onto a usable legal cell");
static_assert(ap::AllowsMove(4, 4, true, [](int, int) { return true; }),
	"deployer with the full 3x3 usable");
static_assert(ap::AllowsMove(0, 0, true, [](int, int) { return true; }) == false,
	"deployer cannot stand on the grid edge");
static_assert(ap::AllowsTarget(
				  ap::TargetAction::ForceAttack, ap::Role::Combat,
				  ap::TargetFacts{
					  .relation = ap::Relation::Own,
					  .visible = true,
					  .building = true,
					  .infantry = false,
					  .capturable = false,
					  .spyable = false,
					  .damaged = false,
					  .selling = true,
				  },
				  false) == false,
	"own building under sell cannot be force-fired");
namespace
{
	constexpr std::uint64_t kParsedMax = [] {
		std::uint64_t out = 0;
		return ap::ParseUnsigned("1099511627775", out) ? out : ~std::uint64_t{0};
	}();
}
static_assert(kParsedMax == 0xffffffffffULL, "the default parse max is 2^40-1, inclusive");

// ---------------------------------------------------------------------------
// Targeting
// ---------------------------------------------------------------------------

TEST_CASE("the happy path for every action is legal, and hiding the target kills it", "[targeting][smoke]")
{
	// 普通合法动作: each action has exactly one home-team story that must
	// pass, and the same story with the target hidden must fail.

	SECTION("attack: a combat unit fires at a visible enemy")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Attack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x05u)));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Attack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x04u)));
	}

	SECTION("force attack: the same enemy, forced")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x05u)));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x04u)));
	}

	SECTION("capture: an engineer takes an enemy building")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(ap::Relation::Enemy, 0x0bu)));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(ap::Relation::Enemy, 0x0au)));
	}

	SECTION("repair: an engineer fixes an own damaged building")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, Facts(ap::Relation::Own, 0x23u)));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, Facts(ap::Relation::Own, 0x22u)));
	}

	SECTION("infiltrate: a spy enters an enemy spyable building")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x13u)));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x12u)));
	}

	SECTION("disguise: a spy copies an enemy infantryman")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Disguise, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x05u)));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Disguise, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x04u)));
	}
}

TEST_CASE("plain attack only ever fires at a visible enemy", "[targeting][attack]")
{
	SECTION("a visible enemy is fair game, vehicle or building, frozen or not")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Attack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x01u), false));
		CHECK(ap::AllowsTarget(ap::TargetAction::Attack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x03u), false));
		// The temporal flag only guards own force-fire targets; plain enemy
		// fire stays legal either way.
		CHECK(ap::AllowsTarget(ap::TargetAction::Attack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x05u), true));
	}

	SECTION("any non-enemy relation is untouchable by plain fire")
	{
		for (const auto relation : {ap::Relation::Own, ap::Relation::Ally, ap::Relation::Neutral, ap::Relation::Unknown})
		{
			CAPTURE(static_cast<int>(relation));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Attack, ap::Role::Combat, Facts(relation, 0x7fu), false));
		}
	}

	SECTION("only combat units may plain-fire")
	{
		for (const auto role : {ap::Role::Engineer, ap::Role::Spy, ap::Role::Other})
		{
			CAPTURE(static_cast<int>(role));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Attack, role, Facts(ap::Relation::Enemy, 0x7fu), false));
		}
	}

	SECTION("a hidden enemy is never plain-fired")
	{
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Attack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x00u), false));
	}
}

TEST_CASE("force attack reaches enemy, neutral and own, minus frozen own and sell-in-progress", "[targeting][force]")
{
	SECTION("enemies and neutrals can always be forced")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x7fu), false));
		// The temporal flag does not shield enemies or neutrals.
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x7fu), true));
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Neutral, 0x7fu), false));
	}

	SECTION("own units can be forced; own buildings only while not selling")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Own, 0x01u), false));
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Own, 0x03u), false));
		// 假卖: an own building already being torn down refuses force fire.
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Own, 0x43u), false));
		// The selling fact is a building-only concept; a unit carrying it is
		// treated as not selling.
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Own, 0x45u), false));
	}

	SECTION("frozen own targets refuse force fire")
	{
		// 禁自冷冻: the temporal shield covers every own thing.
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Own, 0x01u), true));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Own, 0x43u), true));
	}

	SECTION("allies and unknowns are protected even from force fire")
	{
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Ally, 0x7fu), false));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Unknown, 0x7fu), false));
	}

	SECTION("non-combat roles never force fire, and hidden targets never take force fire")
	{
		for (const auto role : {ap::Role::Engineer, ap::Role::Spy, ap::Role::Other})
		{
			CAPTURE(static_cast<int>(role));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, role, Facts(ap::Relation::Enemy, 0x7fu), false));
		}
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Enemy, 0x7eu), false));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, Facts(ap::Relation::Own, 0x42u), false));
	}

	SECTION("the temporal argument defaults to false")
	{
		const auto ownUnit = Facts(ap::Relation::Own, 0x01u);
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, ownUnit)
			== ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, ownUnit, false));
	}
}

TEST_CASE("capture takes only capturable enemy or neutral buildings", "[targeting][capture]")
{
	SECTION("enemy and neutral capturable buildings can be taken")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(ap::Relation::Enemy, 0x0bu), false));
		CHECK(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(ap::Relation::Neutral, 0x0bu), false));
	}

	SECTION("own, allied and unknown property is never capturable")
	{
		for (const auto relation : {ap::Relation::Own, ap::Relation::Ally, ap::Relation::Unknown})
		{
			CAPTURE(static_cast<int>(relation));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(relation, 0x7fu), false));
		}
	}

	SECTION("engineers only, buildings only, capturable only")
	{
		for (const auto role : {ap::Role::Combat, ap::Role::Spy, ap::Role::Other})
		{
			CAPTURE(static_cast<int>(role));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Capture, role, Facts(ap::Relation::Enemy, 0x0bu), false));
		}
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(ap::Relation::Enemy, 0x0du), false));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(ap::Relation::Enemy, 0x03u), false));
	}

	SECTION("hidden foundations cannot be captured")
	{
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(ap::Relation::Enemy, 0x0au), false));
	}

	SECTION("a selling or frozen enemy building stays capturable")
	{
		// Runtime verification owed: whether the engine still honours an
		// engineer entering a building that just started selling, or one
		// inside a chrono freeze. The policy layer itself treats both as
		// capturable.
		CHECK(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(ap::Relation::Enemy, 0x4bu), false));
		CHECK(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, Facts(ap::Relation::Enemy, 0x0bu), true));
	}
}

TEST_CASE("repair is engineer-only on own damaged buildings not under sell", "[targeting][repair]")
{
	SECTION("an own damaged building can be repaired")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, Facts(ap::Relation::Own, 0x23u), false));
	}

	SECTION("foreign, undamaged or selling buildings refuse repair")
	{
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, Facts(ap::Relation::Enemy, 0x2bu), false));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, Facts(ap::Relation::Neutral, 0x2bu), false));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, Facts(ap::Relation::Own, 0x03u), false));
		// 假卖: no repair orders while the sell animation is already running.
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, Facts(ap::Relation::Own, 0x63u), false));
	}

	SECTION("engineers only, buildings only, visible only")
	{
		for (const auto role : {ap::Role::Combat, ap::Role::Spy, ap::Role::Other})
		{
			CAPTURE(static_cast<int>(role));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Repair, role, Facts(ap::Relation::Own, 0x23u), false));
		}
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, Facts(ap::Relation::Own, 0x25u), false));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, Facts(ap::Relation::Own, 0x22u), false));
	}
}

TEST_CASE("infiltration is spy-on-enemy-spyable-building, nothing else", "[targeting][infiltrate]")
{
	SECTION("an enemy spyable building admits a spy")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x13u), false));
	}

	SECTION("self-theft is impossible: own, allied, neutral and unknown all refuse")
	{
		// 禁自偷: the classic "spy on your own spyable building" trick (and
		// its ally/neutral/unknown variants) must never produce an order.
		for (const auto relation : {ap::Relation::Own, ap::Relation::Ally, ap::Relation::Neutral, ap::Relation::Unknown})
		{
			CAPTURE(static_cast<int>(relation));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, Facts(relation, 0x13u), false));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, Facts(relation, 0x7fu), false));
		}
	}

	SECTION("buildings only, spyable only, spies only")
	{
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x15u), false));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x03u), false));
		for (const auto role : {ap::Role::Combat, ap::Role::Engineer, ap::Role::Other})
		{
			CAPTURE(static_cast<int>(role));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Infiltrate, role, Facts(ap::Relation::Enemy, 0x13u), false));
		}
	}

	SECTION("hidden buildings admit no spy")
	{
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x12u), false));
	}
}

TEST_CASE("disguise copies enemy infantry only", "[targeting][disguise]")
{
	SECTION("an enemy infantryman can be copied")
	{
		CHECK(ap::AllowsTarget(ap::TargetAction::Disguise, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x05u), false));
		// The building flag is irrelevant here; a fact set claiming both is
		// answered by the infantry rule.
		CHECK(ap::AllowsTarget(ap::TargetAction::Disguise, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x07u), false));
	}

	SECTION("own, allied, neutral and unknown infantry cannot be copied")
	{
		for (const auto relation : {ap::Relation::Own, ap::Relation::Ally, ap::Relation::Neutral, ap::Relation::Unknown})
		{
			CAPTURE(static_cast<int>(relation));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Disguise, ap::Role::Spy, Facts(relation, 0x05u), false));
		}
	}

	SECTION("spies only, visible only")
	{
		for (const auto role : {ap::Role::Combat, ap::Role::Engineer, ap::Role::Other})
		{
			CAPTURE(static_cast<int>(role));
			CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Disguise, role, Facts(ap::Relation::Enemy, 0x05u), false));
		}
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Disguise, ap::Role::Spy, Facts(ap::Relation::Enemy, 0x04u), false));
	}
}

TEST_CASE("an invisible target refuses every action for every role", "[targeting][hidden]")
{
	// 隐藏目标: with visibility off, nothing else about the target matters.
	const unsigned allFacts = 0x7eu; // every fact except visibility
	for (const auto action : kActions)
	{
		CAPTURE(static_cast<int>(action));
		for (const auto role : kRoles)
		{
			CAPTURE(static_cast<int>(role));
			for (const auto relation : kRelations)
			{
				CAPTURE(static_cast<int>(relation));
				for (const bool temporal : {false, true})
				{
					CAPTURE(temporal);
					CHECK_FALSE(ap::AllowsTarget(action, role, Facts(relation, allFacts), temporal));
				}
			}
		}
	}
}

TEST_CASE("unknown ownership refuses every action", "[targeting][unknown]")
{
	// 未知归属: an unseen house is nobody's enemy, nobody's ally and nobody's
	// property. No order may be produced against it under any fact mix.
	const unsigned packs[] = {0x01u, 0x03u, 0x05u, 0x0bu, 0x13u, 0x23u, 0x63u, 0x7fu};
	for (const auto action : kActions)
	{
		CAPTURE(static_cast<int>(action));
		for (const auto role : kRoles)
		{
			CAPTURE(static_cast<int>(role));
			for (const unsigned pack : packs)
			{
				CAPTURE(pack);
				for (const bool temporal : {false, true})
				{
					CAPTURE(temporal);
					CHECK_FALSE(ap::AllowsTarget(action, role, Facts(ap::Relation::Unknown, pack), temporal));
				}
			}
		}
	}
}

TEST_CASE("orders in flight are re-answered from fresh facts", "[targeting][flip]")
{
	// 订单路上易主: the bridge gathers facts twice - once when the order is
	// issued and once when it is executed. The policy itself is a pure
	// function, so these tests document how a mid-flight ownership flip
	// changes the verdict on the re-check. Whether the bridge really re-checks
	// at execution time is a runtime integration question (owed in-game).

	SECTION("an attacked enemy that turns own mid-flight must be dropped")
	{
		auto tank = Facts(ap::Relation::Enemy, 0x05u); // visible enemy infantry
		REQUIRE(ap::AllowsTarget(ap::TargetAction::Attack, ap::Role::Combat, tank, false));
		tank.relation = ap::Relation::Own;
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Attack, ap::Role::Combat, tank, false));
		// The only way to keep firing on it now is an explicit force order.
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, tank, false));
	}

	SECTION("a spy target that turns allied bounces the spy off")
	{
		auto lab = Facts(ap::Relation::Enemy, 0x13u); // enemy spyable lab
		REQUIRE(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, lab, false));
		lab.relation = ap::Relation::Ally;
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Infiltrate, ap::Role::Spy, lab, false));
		CHECK_FALSE(ap::AllowsTemporalEffect(lab.relation)); // no freezing allies either
	}

	SECTION("a capturable enemy building that turns own switches capture for repair")
	{
		auto yard = Facts(ap::Relation::Enemy, 0x2bu); // visible, building, capturable, damaged
		REQUIRE(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, yard, false));
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, yard, false)); // not ours yet
		yard.relation = ap::Relation::Own;
		CHECK_FALSE(ap::AllowsTarget(ap::TargetAction::Capture, ap::Role::Engineer, yard, false));
		CHECK(ap::AllowsTarget(ap::TargetAction::Repair, ap::Role::Engineer, yard, false)); // damaged and ours now
	}

	SECTION("an own building under sell becomes forceable once the enemy takes it")
	{
		auto depot = Facts(ap::Relation::Own, 0x63u); // own damaged building, sell in progress
		REQUIRE_FALSE(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, depot, false));
		REQUIRE(ap::AllowsSale(true, false, true) == false); // the fake-sell guard itself
		depot.relation = ap::Relation::Enemy;
		CHECK(ap::AllowsTarget(ap::TargetAction::ForceAttack, ap::Role::Combat, depot, false));
		// The sale command is off the table regardless of who owns it now.
		CHECK(ap::AllowsSale(false, false, false) == false);
	}
}

// ---------------------------------------------------------------------------
// Standalone effects and the sale guard
// ---------------------------------------------------------------------------

TEST_CASE("the infiltration effect is exactly enemy plus spy plus spyable", "[effect][infiltrate]")
{
	int grants = 0;
	for (const auto relation : kRelations)
	{
		CAPTURE(static_cast<int>(relation));
		for (const bool isSpy : {false, true})
		{
			CAPTURE(isSpy);
			for (const bool spyable : {false, true})
			{
				CAPTURE(spyable);
				const bool expected = relation == ap::Relation::Enemy && isSpy && spyable;
				CHECK(ap::AllowsInfiltrationEffect(relation, isSpy, spyable) == expected);
				grants += expected ? 1 : 0;
			}
		}
	}
	// Exactly one combination in the whole space may pass.
	CHECK(grants == 1);
}

TEST_CASE("temporal effects reach enemy and neutral only", "[effect][temporal]")
{
	CHECK(ap::AllowsTemporalEffect(ap::Relation::Enemy));
	CHECK(ap::AllowsTemporalEffect(ap::Relation::Neutral));
	// 禁自冷冻: own, allied and unknown houses are never frozen.
	CHECK_FALSE(ap::AllowsTemporalEffect(ap::Relation::Own));
	CHECK_FALSE(ap::AllowsTemporalEffect(ap::Relation::Ally));
	CHECK_FALSE(ap::AllowsTemporalEffect(ap::Relation::Unknown));
}

TEST_CASE("force ground fire needs a visible, non-temporal combat unit", "[effect][forceground]")
{
	for (const auto role : kRoles)
	{
		CAPTURE(static_cast<int>(role));
		for (const bool visible : {false, true})
		{
			CAPTURE(visible);
			for (const bool temporal : {false, true})
			{
				CAPTURE(temporal);
				const bool expected = role == ap::Role::Combat && visible && !temporal;
				CHECK(ap::AllowsForceGround(role, visible, temporal) == expected);
			}
		}
	}
}

TEST_CASE("a sale needs an owned, sellable, not-already-selling building", "[sale]")
{
	// owned x unsellable x selling: eight combinations, exactly one legal.
	int grants = 0;
	for (const bool owned : {false, true})
	{
		CAPTURE(owned);
		for (const bool unsellable : {false, true})
		{
			CAPTURE(unsellable);
			for (const bool selling : {false, true})
			{
				CAPTURE(selling);
				const bool expected = owned && !unsellable && !selling;
				CHECK(ap::AllowsSale(owned, unsellable, selling) == expected);
				grants += expected ? 1 : 0;
			}
		}
	}
	CHECK(grants == 1);
	// 假卖: a second sell command while the engine is already tearing the
	// building down (selling), or against a type that refuses sales
	// (unsellable), must never go out.
}

// ---------------------------------------------------------------------------
// Wire bounds and moves
// ---------------------------------------------------------------------------

TEST_CASE("the wire grid is exactly 0..511 on both axes", "[bounds]")
{
	CHECK(ap::InWireBounds(0, 0));
	CHECK(ap::InWireBounds(511, 0));
	CHECK(ap::InWireBounds(0, 511));
	CHECK(ap::InWireBounds(511, 511)); // extreme corner of the wire envelope
	CHECK(ap::InWireBounds(255, 255)); // corner of the largest real YR map
	CHECK_FALSE(ap::InWireBounds(-1, 0));
	CHECK_FALSE(ap::InWireBounds(0, -1));
	CHECK_FALSE(ap::InWireBounds(512, 0));
	CHECK_FALSE(ap::InWireBounds(0, 512));
	CHECK_FALSE(ap::InWireBounds(-1, -1));
	CHECK_FALSE(ap::InWireBounds(512, 512));
	// Overflow-hardened rejects, far beyond the grid.
	CHECK_FALSE(ap::InWireBounds(std::numeric_limits<int>::min(), 0));
	CHECK_FALSE(ap::InWireBounds(0, std::numeric_limits<int>::min()));
	CHECK_FALSE(ap::InWireBounds(std::numeric_limits<int>::max(), 0));
	CHECK_FALSE(ap::InWireBounds(0, std::numeric_limits<int>::max()));
	CHECK_FALSE(ap::InWireBounds(std::numeric_limits<int>::min(), std::numeric_limits<int>::max()));
}

TEST_CASE("moves consult the centre cell, deployers need the whole 3x3", "[move]")
{
	CellProbe probe;

	SECTION("a plain move onto a usable legal cell is allowed and consults one cell")
	{
		CHECK(ap::AllowsMove(16, 16, false, probe));
		CHECK(probe.calls == 1);
		CHECK_FALSE(probe.sawOffGrid);
	}

	SECTION("a plain move onto an unusable cell is refused")
	{
		probe.blocked.insert({16, 16});
		CHECK_FALSE(ap::AllowsMove(16, 16, false, probe));
	}

	SECTION("a plain move does not care about the neighbourhood")
	{
		for (int dx = -1; dx <= 1; ++dx)
			for (int dy = -1; dy <= 1; ++dy)
				if (dx || dy)
					probe.blocked.insert({16 + dx, 16 + dy});
		CHECK(ap::AllowsMove(16, 16, false, probe)); // centre usable, ring not: fine
		CHECK(probe.calls == 1);
	}

	SECTION("a plain move may land on the very edge of the wire grid")
	{
		CHECK(ap::AllowsMove(511, 511, false, probe));
		CHECK(ap::AllowsMove(0, 0, false, probe));
	}

	SECTION("a deployer with the full foundation usable is allowed")
	{
		CHECK(ap::AllowsMove(16, 16, true, probe));
		CHECK(probe.calls == 9); // centre plus ring, each consulted exactly once
		CHECK_FALSE(probe.sawOffGrid);
	}

	SECTION("a deployer with any unusable ring cell is refused")
	{
		probe.blocked.insert({16, 17});
		CHECK_FALSE(ap::AllowsMove(16, 16, true, probe));
		// Early exit is an implementation choice; all we demand here is the
		// refusal and that no off-grid coordinate reached the callback.
		CHECK_FALSE(probe.sawOffGrid);
	}

	SECTION("a deployer on the grid edge is refused in every direction")
	{
		// 地图边缘: the foundation would hang off the wire grid, so the
		// bounds check catches the off-grid ring cell before the callback
		// ever sees it.
		const std::pair<int, int> edges[] = {
			{0, 16}, {511, 16}, {16, 0}, {16, 511}, {0, 0}, {511, 511},
		};
		for (const auto& [x, y] : edges)
		{
			CellProbe edge;
			CHECK_FALSE(ap::AllowsMove(x, y, true, edge));
			CHECK_FALSE(edge.sawOffGrid);
		}
	}

	SECTION("coordinates outside the wire grid are refused without consulting the map")
	{
		const std::pair<int, int> offGrid[] = {
			{-1, 0},
			{0, -1},
			{512, 0},
			{0, 512},
			{-1, -1},
			{512, 512},
			{std::numeric_limits<int>::min(), std::numeric_limits<int>::min()},
			{std::numeric_limits<int>::max(), std::numeric_limits<int>::max()},
		};
		for (const auto& [x, y] : offGrid)
		{
			CAPTURE(x, y);
			CellProbe unused;
			CHECK_FALSE(ap::AllowsMove(x, y, false, unused));
			CHECK(unused.calls == 0); // the callback never runs for illegal wire coordinates
			CHECK_FALSE(ap::AllowsMove(x, y, true, unused));
			CHECK(unused.calls == 0);
		}
	}
}

// ---------------------------------------------------------------------------
// Strict decimal parsing
// ---------------------------------------------------------------------------

TEST_CASE("ParseUnsigned accepts strict decimal within the given max", "[parse]")
{
	std::uint64_t out = 0;

	SECTION("plain decimal, leading zeros included")
	{
		CHECK(ap::ParseUnsigned("0", out));
		CHECK(out == 0);
		CHECK(ap::ParseUnsigned("7", out));
		CHECK(out == 7);
		CHECK(ap::ParseUnsigned("511", out));
		CHECK(out == 511); // top wire coordinate
		CHECK(ap::ParseUnsigned("000123", out));
		CHECK(out == 123);
		CHECK(ap::ParseUnsigned("0000000000000000000000000000000000000000", out));
		CHECK(out == 0); // a long zero prefix never overflows
	}

	SECTION("the default max is 2^40-1, inclusive")
	{
		CHECK(ap::ParseUnsigned("1099511627775", out)); // 0xffffffffff, exactly the default max
		CHECK(out == 0xffffffffffULL);
		CHECK(ap::ParseUnsigned("4294967295", out)); // a plain uint32 value fits easily
		CHECK(out == 4294967295ULL);
	}

	SECTION("a custom max is honoured, inclusive at the boundary")
	{
		CHECK(ap::ParseUnsigned("99", out, 100));
		CHECK(out == 99);
		CHECK(ap::ParseUnsigned("100", out, 100));
		CHECK(out == 100); // exactly max
		CHECK(ap::ParseUnsigned("5", out, 5));
		CHECK(out == 5);
		CHECK(ap::ParseUnsigned("0", out, 0));
		CHECK(out == 0); // a max of zero admits only all-zero strings
		CHECK(ap::ParseUnsigned("00", out, 0));
		CHECK(out == 0);
		CHECK(ap::ParseUnsigned("18446744073709551615", out, ~std::uint64_t{0}));
		CHECK(out == ~std::uint64_t{0}); // all twenty digits, no overflow
	}
}

TEST_CASE("ParseUnsigned rejects every non-decimal shape and preserves the output", "[parse]")
{
	constexpr std::uint64_t kSentinel = 42;
	const char* rejects[] = {
		nullptr,
		"",
		"+5", "-0", " 1", "1 ", "1\t", "1\n", // signs and whitespace are not digits
		"x1", "1x", "1x2", "0x1f", "1.5", "1e3", "12,3", // digit lookalikes
		"\x01" "2", "\xa5" "5", // control and high-byte characters, non-ASCII digit glyphs included
		"--", "++", "  ",
	};
	for (const char* text : rejects)
	{
		CAPTURE(text ? text : "(null)");
		std::uint64_t out = kSentinel;
		CHECK_FALSE(ap::ParseUnsigned(text, out));
		CHECK(out == kSentinel); // a rejected parse never touches the output
	}
}

TEST_CASE("ParseUnsigned refuses overflow at any max without wraparound", "[parse]")
{
	constexpr std::uint64_t kSentinel = 7;

	SECTION("just past the default max")
	{
		std::uint64_t out = kSentinel;
		CHECK_FALSE(ap::ParseUnsigned("1099511627776", out)); // 2^40, one past the default max
		CHECK(out == kSentinel);
	}

	SECTION("far past the default max, no matter how many digits")
	{
		std::uint64_t out = kSentinel;
		CHECK_FALSE(ap::ParseUnsigned("999999999999999999999999999999", out));
		CHECK(out == kSentinel);
	}

	SECTION("custom small max")
	{
		std::uint64_t out = kSentinel;
		CHECK_FALSE(ap::ParseUnsigned("101", out, 100)); // one past
		CHECK_FALSE(ap::ParseUnsigned("1000", out, 100)); // way past
		CHECK(out == kSentinel);
	}

	SECTION("a max below the first digit refuses immediately")
	{
		std::uint64_t out = kSentinel;
		CHECK_FALSE(ap::ParseUnsigned("4", out, 3)); // the digit itself exceeds the max
		CHECK_FALSE(ap::ParseUnsigned("34", out, 3)); // the second digit exceeds the max
		CHECK(out == kSentinel);
	}

	SECTION("the 2^64 boundary and the classic wraparound probes")
	{
		std::uint64_t out = kSentinel;
		CHECK(ap::ParseUnsigned("18446744073709551615", out, ~std::uint64_t{0}));
		CHECK(out == ~std::uint64_t{0});
		// Re-arm the sentinel: the preservation contract protects whatever the
		// output holds at the time of the rejected parse, not some older value.
		out = kSentinel;
		// A naive 64-bit accumulator would wrap "2^64 + k" back into range;
		// the parser must refuse instead. k=1 and k=2 wrap to 1 and 2.
		CHECK_FALSE(ap::ParseUnsigned("18446744073709551616", out, ~std::uint64_t{0}));
		CHECK_FALSE(ap::ParseUnsigned("18446744073709551617", out, ~std::uint64_t{0}));
		CHECK(out == kSentinel);
		// ...and a 21st digit can never be absorbed.
		CHECK_FALSE(ap::ParseUnsigned("184467440737095516150", out, ~std::uint64_t{0}));
	}

	SECTION("a partial number followed by garbage leaves the output alone")
	{
		std::uint64_t out = kSentinel;
		CHECK_FALSE(ap::ParseUnsigned("1099511627776x", out)); // overflows before the 'x'
		CHECK_FALSE(ap::ParseUnsigned("10995116277x", out)); // 'x' after a valid prefix
		CHECK(out == kSentinel);
	}
}

// ---------------------------------------------------------------------------
// The regression net
// ---------------------------------------------------------------------------

TEST_CASE("the implementation matches the rule table over the whole fact space", "[exhaustive]")
{
	// Cross-checks every (action, role, relation, fact bit pack, temporal)
	// combination - 61,440 in all - against the independent restatement of
	// the arena rules in ExpectedAllow. This is the regression net for any
	// future policy edit: if someone nudges a rule, this case pinpoints the
	// exact combination that moved.
	std::uint64_t mismatches = 0;
	std::string first;
	for (const auto action : kActions)
	{
		for (const auto role : kRoles)
		{
			for (const auto relation : kRelations)
			{
				for (unsigned bits = 0; bits < 0x80u; ++bits)
				{
					for (const bool temporal : {false, true})
					{
						const auto facts = Facts(relation, bits);
						if (ap::AllowsTarget(action, role, facts, temporal)
							!= ExpectedAllow(action, role, facts, temporal))
						{
							++mismatches;
							if (first.empty())
								first = "action=" + std::to_string(static_cast<int>(action))
									+ " role=" + std::to_string(static_cast<int>(role))
									+ " relation=" + std::to_string(static_cast<int>(relation))
									+ " bits=" + std::to_string(bits)
									+ " temporal=" + (temporal ? "true" : "false");
						}
					}
				}
			}
		}
	}
	INFO("first mismatch: " << first);
	CHECK(mismatches == 0);
}
