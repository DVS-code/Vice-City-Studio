# Starts the game under Larp, muted, with Larp capturing frames to a folder, for -Seconds, then stops THIS game process.
# Start it ONLY through hidden.ps1 (a hidden desktop), never on the user's desktop:
#   powershell -File hidden.ps1 -Script "<kit>\game-run.ps1" -TimeoutSec 300
# Needs a Larp folder of our own (not the user's) with bin\larp.exe, whose mods folder the app or `vicerpf mod install`
# filled. Frames come from Larp's own capture (LARP_CAPTURE...), so nothing reads the screen.
param([string]$Larp = $env:KIT_LARP, [string]$Game = $(if($env:KIT_GAME){$env:KIT_GAME}else{'C:\Games\GTA6\GTA6\game_scarlett_master.exe'}),
      [string]$Shots = 'run', [int]$Seconds = 245)
$w = $Larp
Add-Type -TypeDefinition (Get-Content "$PSScriptRoot\low.cs" -Raw)   # mutes the game's audio session
$env:LARP_CACHE_DIR="$w\cache"; $env:LARP_DATA_DIR="$w\data"; $env:LARP_DLSS_PATH="$w\bin\dlss"; $env:LARP_FSR_PATH="$w\bin\fsr"; $env:LARP_BORDERLESS='0'
$env:LARP_CAPTURE="$w\$Shots"; $env:LARP_CAPTURE_WORLD='1'; $env:LARP_CAPTURE_WORLD_EVERY='20'; $env:LARP_INPUT_SCRIPT="$w\in.txt"
New-Item -ItemType Directory -Force "$w\$Shots" | Out-Null
$p=Start-Process -PassThru -FilePath "$w\bin\larp.exe" -WorkingDirectory $w -ArgumentList 'run',$Game,'--execute','--','-skipToIIS' -RedirectStandardOutput "$w\out.txt" -RedirectStandardError "$w\err.txt"
Set-Content "$w\pid.txt" $p.Id; "pid $($p.Id)"; $t=Get-Date; $m=0
while(((Get-Date)-$t).TotalSeconds -lt $Seconds -and -not $p.HasExited){ $r=[Low]::Set($p.Id,$true); if($r -ne $m){"muted $r"; $m=$r}; Start-Sleep -Milliseconds 400; if((Test-Path "$w\mods\vicerpf_mods.log") -and (Select-String -Path "$w\mods\vicerpf_mods.log" -Pattern 'RIG DONE' -SimpleMatch -Quiet)){ 'done'; Start-Sleep 1; break } }
"exited $($p.HasExited)"; if(-not $p.HasExited){ Stop-Process -Id $p.Id -Force }
