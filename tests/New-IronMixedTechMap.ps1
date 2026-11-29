param([string]$Source='runtime/reference-map.dat',[string]$Out='runtime/iron-mixed-tech.dat')
# Stock prerequisites, weapons and damage. Accelerate construction and extend
# yard sight for observation. The opponent builds its own structures.
$enc=[Text.Encoding]::Latin1
$map=[IO.File]::ReadAllText((Resolve-Path $Source),$enc)
$map=$map -replace '(?m)^0=95116\r?$','0=106082' -replace '(?m)^1=106076\r?$','1=98071'
$map=$map.Replace('[Structures]',"[Structures]`r`n1026550=Neutral,NACNST,256,76,99,0,None,0,0,1,0,0,None,None,None,0,0")
$map+="`r`n[General]`r`nBuildSpeed=0.05`r`n[GACNST]`r`nSight=25`r`n"
$file=[IO.File]::Open($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out),[IO.FileMode]::CreateNew)
try { $file.Write($enc.GetBytes($map)) } finally { $file.Dispose() }
