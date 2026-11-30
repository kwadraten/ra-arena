@echo off
setlocal EnableExtensions
rem ===========================================================================
rem  native/arena_policy.h policy tests - Catch2 v3.8.1 via CMake + CTest.
rem
rem  Usage:
rem    native\tests\run.cmd [build-dir]
rem
rem  - arena_policy.h is engine-free C++, so the tests build x64 (falls back
rem    to x86 if the host lacks the x64 toolchain); the arch has no bearing
rem    on the rules under test.
rem  - Uses the CMake + Ninja shipped with the VS 18 BuildTools (same
rem    prerequisite as native\build.cmd).
rem  - Default build dir: %TEMP%\ra-arena-policy-tests, so nothing is written
rem    inside the repository.
rem  - First run downloads the pinned Catch2 v3.8.1 sources via CMake
rem    FetchContent; the version is pinned by commit hash in CMakeLists.txt.
rem
rem  Note: this script deliberately avoids parenthesized if-blocks, because
rem  the VS paths contain "(x86)" and cmd's block parser does not respect
rem  quotes when matching parentheses.
rem ===========================================================================

set "BUILD=%~1"
if "%BUILD%"=="" set "BUILD=%TEMP%\ra-arena-policy-tests"

rem %~dp0 ends in a backslash; normalize the tests dir without it.
for %%I in ("%~dp0.") do set "TESTS_DIR=%%~fI"

set "VSCOMMON=C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake"
set "CMAKE=%VSCOMMON%\CMake\bin\cmake.exe"
set "CTEST=%VSCOMMON%\CMake\bin\ctest.exe"
set "NINJA=%VSCOMMON%\Ninja\ninja.exe"

set "VSDEVCMD=C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\Tools\VsDevCmd.bat"

if not exist "%VSDEVCMD%" echo error: VS 18 BuildTools not found, same prerequisite as native\build.cmd
if not exist "%VSDEVCMD%" exit /b 1
if not exist "%CMAKE%" echo error: CMake not found: "%CMAKE%"
if not exist "%CMAKE%" exit /b 1
if not exist "%NINJA%" echo error: Ninja not found: "%NINJA%"
if not exist "%NINJA%" exit /b 1

call "%VSDEVCMD%" -arch=x64 -host_arch=x64 >nul 2>nul
where cl.exe >nul 2>nul
if errorlevel 1 call "%VSDEVCMD%" -arch=x86 -host_arch=x64 >nul 2>nul
where cl.exe >nul 2>nul
if errorlevel 1 echo error: cl.exe not on PATH after VS environment setup
if errorlevel 1 exit /b 1

echo === configuring %BUILD% ===
"%CMAKE%" -S "%TESTS_DIR%" -B "%BUILD%" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_MAKE_PROGRAM="%NINJA%"
if errorlevel 1 exit /b 1

echo === building arena_policy_tests ===
"%CMAKE%" --build "%BUILD%"
if errorlevel 1 exit /b 1

echo === running ctest ===
"%CTEST%" --test-dir "%BUILD%" --output-on-failure
if errorlevel 1 exit /b 1

echo === done: policy tests passed ===
