# One muted run of OUR larp-more-better copy ($env:KIT_LARP) for $env:KIT_SECONDS, frames captured by the runner into
# $env:KIT_SHOTS; ends early when the rig logs RIG DONE; stops only this game process. The game: $env:KIT_GAME, or the usual one.
# Start it ONLY through hidden.ps1 (a hidden desktop).
param([string]$Larp = $env:KIT_LARP, [string]$Shots = $(if($env:KIT_SHOTS){$env:KIT_SHOTS}else{'run'}), [int]$Seconds = $(if($env:KIT_SECONDS){[int]$env:KIT_SECONDS}else{120}), [string]$Game = $(if($env:KIT_GAME){$env:KIT_GAME}else{'C:\Games\GTA6\GTA6\game_scarlett_master.exe'}))
$w = $Larp
Add-Type -TypeDefinition (Get-Content "$PSScriptRoot\low.cs" -Raw)
$env:LARP_CACHE_DIR="$w\cache"; $env:LARP_DATA_DIR="$w\data"; $env:LARP_DLSS_PATH="$w\bin\dlss"; $env:LARP_SKIP_NV_PROFILE_PROMPT='1'; $env:LARP_NO_ADVISOR='1'
$env:LARP_CAPTURE="$w\$Shots"; $env:LARP_CAPTURE_WORLD='1'; $env:LARP_CAPTURE_WORLD_EVERY='20'
if(Test-Path "$w\in.txt"){ $env:LARP_INPUT_SCRIPT="$w\in.txt"; $env:LARP_INPUT_SCRIPT_ISOLATE_HOST_PAD="1" }
New-Item -ItemType Directory -Force "$w\$Shots", "$w\logs" | Out-Null
$p=Start-Process -PassThru -FilePath "$w\bin\larp.exe" -WorkingDirectory $w -ArgumentList 'run',$Game,'--execute','--console','series-x','--config',"$w\lmb.toml",'--','-skipToIIS' -RedirectStandardOutput "$w\out.txt" -RedirectStandardError "$w\err.txt"
Set-Content "$w\pid.txt" $p.Id; "pid $($p.Id)"; $t=Get-Date; $m=0
while(((Get-Date)-$t).TotalSeconds -lt $Seconds -and -not $p.HasExited){ $r=[Low]::Set($p.Id,$true); if($r -ne $m){"muted $r"; $m=$r}; Start-Sleep -Milliseconds 400; if((Test-Path "$w\mods\vicerpf_mods.log") -and (Select-String -Path "$w\mods\vicerpf_mods.log" -Pattern 'RIG DONE' -SimpleMatch -Quiet)){ 'done'; Start-Sleep 1; break } }
"exited $($p.HasExited) code $(if($p.HasExited){'{0:X}' -f $p.ExitCode}) after $([int]((Get-Date)-$t).TotalSeconds) s"; if(-not $p.HasExited){ Stop-Process -Id $p.Id -Force }
