# Catch2 + CTest harness for native/arena_policy.h.
#
# The header under test is engine-free C++: it expresses the arena rules
# (no self-theft, no self-freeze, no fake-sell tricks, wire-grid edges,
# strict decimal parsing, and the own-things-only transport gates - board,
# unload and vehicle repair) without touching any YR address. These tests
# therefore build and run on the host with no game or Syringe dependency.
# They do NOT cover the raw YR hooks - that verification is a separate,
# in-game task.
#
# Run via native\tests\run.cmd, or manually from a VS developer prompt:
#   cmake -S native\tests -B <dir> -G Ninja -DCMAKE_BUILD_TYPE=Release
#   cmake --build <dir>
#   ctest --test-dir <dir> --output-on-failure

cmake_minimum_required(VERSION 3.16)

project(ArenaPolicyTests LANGUAGES CXX)

include(FetchContent)

# Pinned Catch2 release v3.8.1:
#   annotated tag object 56809e5282f104c5c8b570e7c2996cdc352d94f1 (GPG-signed)
#   -> commit 2b60af89e23d28eefc081bc930831ee9d45ea58b
# The commit hash is pinned so the fetched sources can never drift.
FetchContent_Declare(
    Catch2
    GIT_REPOSITORY https://github.com/catchorg/Catch2.git
    GIT_TAG        2b60af89e23d28eefc081bc930831ee9d45ea58b
)
FetchContent_MakeAvailable(Catch2)

add_executable(arena_policy_tests arena_policy_tests.cpp roles_test.cpp transport_test.cpp)
target_include_directories(arena_policy_tests PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/..)
target_compile_features(arena_policy_tests PRIVATE cxx_std_20)
target_link_libraries(arena_policy_tests PRIVATE Catch2::Catch2WithMain)

if(MSVC)
    # /utf-8: the test sources carry UTF-8 comments (rule names in Chinese);
    # read them as UTF-8 instead of the host code page to avoid C4819 mojibake.
    target_compile_options(arena_policy_tests PRIVATE /W4 /permissive- /utf-8)
endif()

include(CTest)
if(BUILD_TESTING)
    # One ctest entry per Catch2 TEST_CASE; the module ships in the Catch2 tree.
    list(APPEND CMAKE_MODULE_PATH ${catch2_SOURCE_DIR}/extras)
    include(Catch)
    catch_discover_tests(arena_policy_tests)
endif()
