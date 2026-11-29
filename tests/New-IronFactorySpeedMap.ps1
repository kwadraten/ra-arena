param(
    # Default base: the exact little-piece-of-dune bytes proven to deploy at
    # frame 0 in native YR (recovered verbatim from a completed skirmish run;
    # SHA-256 47f9f309c1377930e9d4a8d5d274e916b851ae37a261de4bea2f592f2fc9d1e3).
    # The stock runtime/native-duel.dat spawn region is too rough for the 3x3
    # construction-yard foundation, so the MCV deploy offer never appears there.
    [string]$Source = "tests/iron-factory-speed-base.dat",
    [string]$Out = "runtime/iron-factory-speed.dat"
)

$ErrorActionPreference = "Stop"
Copy-Item -LiteralPath $Source -Destination $Out -Force

# Local test fixture only: speed up construction so the controlled experiment
# fits in a few minutes of wall time. Stock rules prices, the vehicle lane and
# MultipleFactory=0.8 are untouched; BuildSpeed scales every build duration by
# the same factor for both factory counts, so the 1-vs-2 ratio is preserved.
# Wide construction yard and MCV sight only give the engine more legal
# deploy/place cells; they do not affect production timing.
$rules = @"

[General]
BuildSpeed=0.24

[GACNST]
Sight=20

[AMCV]
Sight=9
"@
$path = (Resolve-Path -LiteralPath $Out).Path
[IO.File]::AppendAllText($path, "`r`n" + $rules + "`r`n", [System.Text.Encoding]::GetEncoding(28591))
