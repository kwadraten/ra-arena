@echo off
setlocal EnableExtensions
rem ===========================================================================
rem  RA Arena native bridge build (x86 SyringeEx plugin, YR 1.001)
rem
rem  Usage:
rem    engines\cncnet\build.cmd [Debug|Release]
rem
rem  Requires:
rem    - Visual Studio Build Tools under
rem        "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools"
rem      (VC + Windows SDK, x86 toolchain)
rem    - YRpp headers at runtime\yrpp  (see engines\cncnet\README.md on how to fetch)
rem
rem  Output: runtime\native\ArenaBridge.dll, loaded by the .NET Arena.
rem ===========================================================================

set "ROOT=%~dp0..\.."
set "OUT_DIR=%~dp0"
set "DLL_DIR=%ROOT%\runtime\native"
set "YRPP=%ROOT%\runtime\yrpp"
set "SRC=%OUT_DIR%arena_native.cpp"
set "CONFIG=%~1"
if "%CONFIG%"=="" set "CONFIG=Release"

if not exist "%SRC%" (
	echo error: %SRC% not found
	exit /b 1
)
if not exist "%YRPP%\Syringe.h" (
	echo error: YRpp not found at %YRPP%
	echo        clone https://github.com/Phobos-developers/YRpp there first
	exit /b 1
)

set "VSDEVCMD=C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\Tools\VsDevCmd.bat"
if not exist "%VSDEVCMD%" set "VSDEVCMD=C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars32.bat"
if not exist "%VSDEVCMD%" (
	echo error: VS 18 BuildTools not found
	exit /b 1
)

call "%VSDEVCMD%" -arch=x86 -host_arch=x64 >nul 2>nul
if errorlevel 1 call "%VSDEVCMD%" -arch=x86 >nul 2>nul
where cl.exe >nul 2>nul
if errorlevel 1 (
	echo error: x86 cl.exe not on PATH after VS environment setup
	exit /b 1
)

set "OBJ_DIR=%OUT_DIR%.obj"
if not exist "%OBJ_DIR%" mkdir "%OBJ_DIR%"
if not exist "%DLL_DIR%" mkdir "%DLL_DIR%"

set "CFLAGS=/nologo /std:c++20 /EHs- /GR- /MT /Gy /GF /arch:SSE2 /Zc:wchar_t /W3 /wd4100 /wd4201 /wd4530 /wd4731 /wd4458 /wd4819 /wd4244 /wd4267 /Fd%OBJ_DIR%\arena_native.pdb /Fo%OBJ_DIR%\\ /I%YRPP% /DSYR_VER=2 /DHAS_EXCEPTIONS=0 /DNOMINMAX /D_CRT_SECURE_NO_WARNINGS /DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0601 /DNTDDI_VERSION=0x06010000 /c"
set "LFLAGS=/nologo /dll /machine:x86 /opt:ref /opt:icf /subsystem:windows /pdb:%OBJ_DIR%\ArenaBridge.pdb /out:%DLL_DIR%\ArenaBridge.dll"

if /i "%CONFIG%"=="Debug" (
	set "CFLAGS=%CFLAGS% /Od /DDEBUG /Zi /MTd"
	set "LFLAGS=%LFLAGS% /debug"
) else (
	set "CFLAGS=%CFLAGS% /O2 /Oy-"
)

echo === compiling arena_native.cpp ^(%CONFIG%^) ===
cl.exe %CFLAGS% "%SRC%"
if errorlevel 1 exit /b 1

echo === linking ArenaBridge.dll ===
link.exe %LFLAGS% "%OBJ_DIR%\arena_native.obj"
if errorlevel 1 exit /b 1

echo === done: %DLL_DIR%\ArenaBridge.dll ===
