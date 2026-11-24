// Catch2 v3 tests for native/arena_policy.h ClassifyRole and NeedsDisguise -
// the role classifier and the disguise gate of the RA Arena YR 1.001 bridge.
//
// Every expectation below is derived from the arena rules of play and from
// two findings measured on the real machine, not from the implementation
// under test:
//
//   1. Engineers carry the Infiltrate flag too (工程师也有 Infiltrate 属性).
//      The game expresses the engineer's building entry through the
//      infiltrate pathway, so a naive "infiltrate means spy" read would
//      misfile the engineer as a spy: it would gain spy-only rights and
//      lose capture and repair. The engineer flag must therefore be
//      answered before infiltrate is ever consulted.
//   2. A spy that already wears the same infantry appearance but of a
//      different faction may still lawfully switch disguises
//      (已有同种步兵外观但不同阵营仍可合法换伪装). Matching the target's type
//      alone does not make a re-disguise a no-op - the faction must match
//      too. A gate that only compared types would make the cross-faction
//      re-disguise cursor disappear and silently block a legal order.
//
// The bridge feeds ClassifyRole from the unit's type flags plus IsArmed
// (arena_special.h ArenaRole: engineer, agent, infiltrate, armed) and feeds
// NeedsDisguise from the spy's current disguise versus the target
// (arena_visibility.h ArenaTargetCursor: Disguise vs the target's type,
// DisguisedAsHouse vs the target's owner). These tests pin the contract
// those two call sites rely on.
//
// What these tests do NOT cover: the raw YR wiring itself - reading the
// flags off a real TechnoClass, or the disguise fields off a real spy - is
// a separate, in-game task (the "runtime verification owed" notes below).

#include <catch2/catch_test_macros.hpp>

#include <string>

#include "arena_policy.h"

namespace ap = arena::policy;

namespace
{
	// A bit pack for ClassifyRole's four booleans:
	//   bit0 engineer, bit1 agent, bit2 infiltrate, bit3 armed.
	constexpr bool Bit(unsigned pack, unsigned bit)
	{
		return (pack & (1u << bit)) != 0;
	}

	constexpr ap::Role Classify(unsigned pack)
	{
		return ap::ClassifyRole(Bit(pack, 0), Bit(pack, 1), Bit(pack, 2), Bit(pack, 3));
	}

	// The classifier restated independently from the arena rules. The
	// exhaustive sweep at the bottom compares the implementation against
	// this restatement over all sixteen flag combinations.
	constexpr ap::Role ExpectedRole(unsigned pack)
	{
		// 工程师也有 Infiltrate 属性 (real machine): the engineer flag is
		// answered first, so an engineer may never be reinterpreted as a
		// spy through its infiltrate flag.
		if (Bit(pack, 0)) return ap::Role::Engineer;
		// A spy needs agent and infiltrate together; neither flag alone
		// makes a spy.
		if (Bit(pack, 1) && Bit(pack, 2)) return ap::Role::Spy;
		// Plain shooters are armed and carry no infiltrate flag.
		return Bit(pack, 3) && !Bit(pack, 2) ? ap::Role::Combat : ap::Role::Other;
	}
}

// ---------------------------------------------------------------------------
// Compile-time spot checks: both functions must stay usable in constant
// expressions, and the two real-machine findings must hold at build time.
// ---------------------------------------------------------------------------
static_assert(ap::ClassifyRole(true, false, true, false) == ap::Role::Engineer,
	"a vanilla engineer carries Infiltrate (real machine) and still is an engineer");
static_assert(ap::ClassifyRole(true, true, true, true) == ap::Role::Engineer,
	"no flag mix smuggles an engineer into the spy branch");
static_assert(ap::ClassifyRole(false, true, true, true) == ap::Role::Spy,
	"agent plus infiltrate is a spy, even armed");
static_assert(ap::ClassifyRole(false, true, false, true) == ap::Role::Combat,
	"an armed agent without infiltrate (Tanya shape) is combat");
static_assert(ap::ClassifyRole(false, false, false, true) == ap::Role::Combat,
	"every armed vehicle reaches the bridge with exactly this shape");
static_assert(ap::NeedsDisguise(true, false),
	"same look, different faction: the re-disguise stays legal (real machine)");
static_assert(!ap::NeedsDisguise(true, true),
	"a perfect copy of this very target needs no new disguise");

// ---------------------------------------------------------------------------
// Role classification
// ---------------------------------------------------------------------------

TEST_CASE("the engineer flag outranks infiltrate: an engineer is never a spy", "[role][engineer]")
{
	// 工程师也有 Infiltrate 属性 (real machine). If any engineer combination
	// flipped to Spy, the engineer would be handed spy-only rights and
	// stripped of capture and repair; if it flipped to Combat or Other, a
	// legal engineer order would be refused instead.

	SECTION("the vanilla engineer: engineer and infiltrate flags, unarmed")
	{
		// The real machine shows the engineer carrying Infiltrate. Whether
		// the engine also sets Agent on it is not relied upon: both
		// variants must answer Engineer.
		CHECK(ap::ClassifyRole(true, false, true, false) == ap::Role::Engineer);
		CHECK(ap::ClassifyRole(true, true, true, false) == ap::Role::Engineer);
	}

	SECTION("every engineer combination answers engineer")
	{
		for (unsigned pack = 0; pack < 0x10u; ++pack)
		{
			if (!Bit(pack, 0))
				continue;
			CAPTURE(pack);
			CHECK(Classify(pack) == ap::Role::Engineer);
		}
	}

	SECTION("only the engineer flag separates an engineer from a spy")
	{
		// Agent plus infiltrate is the spy's signature, and the engineer
		// carries infiltrate too: with both flags set, the engineer bit
		// alone decides. Flipping just that bit must flip the verdict.
		CHECK(ap::ClassifyRole(false, true, true, false) == ap::Role::Spy);
		CHECK(ap::ClassifyRole(true, true, true, false) == ap::Role::Engineer);
	}

	SECTION("an armed engineer stays an engineer")
	{
		// A ruleset that gives the engineer a weapon must not turn it into
		// a plain shooter: capture and repair stay reachable, plain attack
		// stays closed (that split is AllowsTarget's business, tested in
		// arena_policy_tests.cpp).
		CHECK(ap::ClassifyRole(true, false, true, true) == ap::Role::Engineer);
		CHECK(ap::ClassifyRole(true, false, false, true) == ap::Role::Engineer);
	}
}

TEST_CASE("a spy needs agent and infiltrate together", "[role][spy]")
{
	SECTION("the vanilla spy: agent plus infiltrate")
	{
		CHECK(ap::ClassifyRole(false, true, true, false) == ap::Role::Spy);
	}

	SECTION("an armed spy does not degrade into combat")
	{
		// A spy with a sidearm (a modded ruleset) keeps its spy rights:
		// agent plus infiltrate is answered before armed is consulted, so
		// the weapon cannot buy its way past the spy branch.
		CHECK(ap::ClassifyRole(false, true, true, true) == ap::Role::Spy);
	}

	SECTION("infiltrate without agent does not make a spy")
	{
		// 工程师也有 Infiltrate 属性: infiltrate is exactly the flag the
		// engineer shares with the spy, so infiltrate alone must never be
		// read as "spy". The agent bit is the separator.
		CHECK(ap::ClassifyRole(false, false, true, false) == ap::Role::Other);
		CHECK(ap::ClassifyRole(false, false, true, true) == ap::Role::Other);
	}

	SECTION("agent without infiltrate does not make a spy")
	{
		CHECK(ap::ClassifyRole(false, true, false, false) == ap::Role::Other);
		CHECK(ap::ClassifyRole(false, true, false, true) == ap::Role::Combat);
	}
}

TEST_CASE("combat is armed, non-engineer and free of the infiltrate flag", "[role][combat]")
{
	SECTION("plain armed units are combat")
	{
		// The bridge feeds every non-infantry (vehicle) with all three type
		// flags false and only IsArmed live, so an armed vehicle must land
		// in Combat here.
		CHECK(ap::ClassifyRole(false, false, false, true) == ap::Role::Combat);
	}

	SECTION("an armed agent without infiltrate is combat")
	{
		// Tanya shape: an agent that carries a weapon but not the
		// infiltrate flag fights as a plain shooter.
		CHECK(ap::ClassifyRole(false, true, false, true) == ap::Role::Combat);
	}

	SECTION("armed alone cannot buy combat")
	{
		// Neither unarmed units, nor armed infiltrators, nor an engineer
		// reach the Combat branch.
		CHECK(ap::ClassifyRole(false, false, false, false) == ap::Role::Other);
		CHECK(ap::ClassifyRole(false, false, true, true) == ap::Role::Other);
		CHECK(ap::ClassifyRole(true, false, true, true) == ap::Role::Engineer);
	}
}

TEST_CASE("everything unremarkable falls to Other", "[role][other]")
{
	// Other holds no targeting rights of its own (see AllowsTarget in
	// arena_policy_tests.cpp), so unarmed helpers can never fire, capture,
	// repair, infiltrate or disguise.

	SECTION("unarmed shapes")
	{
		CHECK(ap::ClassifyRole(false, false, false, false) == ap::Role::Other);
		CHECK(ap::ClassifyRole(false, true, false, false) == ap::Role::Other);
		CHECK(ap::ClassifyRole(false, false, true, false) == ap::Role::Other);
	}

	SECTION("the armed infiltrator boundary")
	{
		// An armed unit carrying infiltrate but neither engineer nor
		// agent: no vanilla type has this shape, and the classifier
		// deliberately answers Other - an infiltrator is not trusted with
		// plain combat rights. If a future ruleset adds such a unit and it
		// must be able to shoot, this is the line to revisit.
		CHECK(ap::ClassifyRole(false, false, true, true) == ap::Role::Other);
	}
}

// ---------------------------------------------------------------------------
// The regression net for the classifier
// ---------------------------------------------------------------------------

TEST_CASE("ClassifyRole matches the rule table over all sixteen flag combinations", "[role][exhaustive]")
{
	// The regression net for any future classifier edit: if someone nudges
	// the branch order - say, testing agent and infiltrate before the
	// engineer flag, which would break the 工程师 Infiltrate finding - or
	// flips a boolean, this case pinpoints the exact combination that
	// moved.
	int mismatches = 0;
	std::string first;
	for (unsigned pack = 0; pack < 0x10u; ++pack)
	{
		if (Classify(pack) != ExpectedRole(pack))
		{
			++mismatches;
			if (first.empty())
				first = "engineer=" + std::to_string(Bit(pack, 0) ? 1 : 0)
					+ " agent=" + std::to_string(Bit(pack, 1) ? 1 : 0)
					+ " infiltrate=" + std::to_string(Bit(pack, 2) ? 1 : 0)
					+ " armed=" + std::to_string(Bit(pack, 3) ? 1 : 0);
		}
	}
	INFO("first mismatch: " << first);
	CHECK(mismatches == 0);
}

TEST_CASE("the classifier keeps its shape: eight engineers, two spies, two combat, four other", "[role][exhaustive]")
{
	// Counts restated independently of any single combination above: the
	// sixteen flag combinations must split exactly this way, so a rule
	// edit cannot move a whole class of units unnoticed.
	int engineers = 0;
	int spies = 0;
	int combat = 0;
	int other = 0;
	for (unsigned pack = 0; pack < 0x10u; ++pack)
	{
		switch (Classify(pack))
		{
		case ap::Role::Engineer: ++engineers; break;
		case ap::Role::Spy: ++spies; break;
		case ap::Role::Combat: ++combat; break;
		case ap::Role::Other: ++other; break;
		}
	}
	CHECK(engineers == 8); // every combination with the engineer flag
	CHECK(spies == 2); // agent plus infiltrate, armed or not
	CHECK(combat == 2); // armed without infiltrate and without the engineer flag, agent or not
	CHECK(other == 4); // the unarmed and the armed infiltrator
}

// ---------------------------------------------------------------------------
// The disguise gate
// ---------------------------------------------------------------------------

TEST_CASE("disguise is needed unless both the type and the faction already match", "[disguise]")
{
	SECTION("a spy wearing the same infantry look of a different faction may still re-disguise")
	{
		// 已有同种步兵外观但不同阵营仍可合法换伪装 (real machine): the spy
		// already looks like an enemy conscript of one house and now
		// targets a conscript of another. The type matches, the faction
		// does not, and the switch is still a legal, meaningful order.
		// NeedsDisguise must answer true so the call site keeps offering
		// the disguise cursor; a naive "return !typeMatches" would have
		// swallowed this order, and that regression is what this check
		// pins.
		CHECK(ap::NeedsDisguise(true, false));
	}

	SECTION("a perfect copy is left alone")
	{
		// The spy already wears this very target's type and faction: a
		// re-disguise would change nothing, so no cursor is offered.
		CHECK_FALSE(ap::NeedsDisguise(true, true));
	}

	SECTION("a different look always needs a disguise, faction notwithstanding")
	{
		// An undisguised spy (or one dressed as something else) starts
		// from a type mismatch; a matching faction cannot rescue it.
		CHECK(ap::NeedsDisguise(false, true));
		CHECK(ap::NeedsDisguise(false, false));
	}
}

TEST_CASE("NeedsDisguise matches the rule table over the whole fact space", "[disguise][exhaustive]")
{
	// Independent restatement: a disguise is needed unless the current
	// appearance already equals the target in type AND faction.
	int grants = 0;
	for (const bool typeMatches : {false, true})
	{
		CAPTURE(typeMatches);
		for (const bool houseMatches : {false, true})
		{
			CAPTURE(houseMatches);
			const bool expected = !(typeMatches && houseMatches);
			CHECK(ap::NeedsDisguise(typeMatches, houseMatches) == expected);
			grants += ap::NeedsDisguise(typeMatches, houseMatches) ? 1 : 0;
		}
	}
	// Exactly three of the four combinations admit a disguise, and the
	// single refusal must be the perfect-copy case.
	CHECK(grants == 3);
	CHECK_FALSE(ap::NeedsDisguise(true, true));
}
