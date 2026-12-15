# Runs a DEBUG build of the app (the test hooks are #if DEBUG) with a file of test commands (VCS_TEST) and waits for it to write END.
# Start it ONLY through hidden.ps1, so the window lives on a desktop nobody sees:
#   powershell -File hidden.ps1 -Script "<kit>\app-run.ps1" -Own "<app folder>" -TimeoutSec 600
# Settings: edit the four paths below (or set them in the environment before hidden.ps1 runs).
$App      = $(if($env:KIT_APP){$env:KIT_APP}else{"$PSScriptRoot\..\..\..\appbuild"})   # folder with "Vice City Studio.exe" and tools\
$Commands = $(if($env:KIT_COMMANDS){$env:KIT_COMMANDS}else{"$PSScriptRoot\t.txt"})     # the test commands, one a line (TESTING.md)
$Data     = $(if($env:KIT_DATA){$env:KIT_DATA}else{"$PSScriptRoot\data"})              # settings.json etc.: a test's own, never the user's
$global:ShotDir = Split-Path $Commands                                                 # the app writes "shot" requests beside the commands; pictures go there too
. "$PSScriptRoot\lib.ps1"
$env:VCS_DATA=$Data; $env:VCS_TEST=$Commands
if($env:KIT_UPDATES){$env:VCS_UPDATES=$env:KIT_UPDATES}
Remove-Item "$Commands.log" -ErrorAction SilentlyContinue   # a stale END would end the run before it starts
$i=New-Object Diagnostics.ProcessStartInfo "$App\Vice City Studio.exe";$i.UseShellExecute=$false;$P=[Diagnostics.Process]::Start($i)
$H=[IntPtr]::Zero
for($n=0;$n -lt 12000;$n++){
 Start-Sleep -Milliseconds 100
 if($P.HasExited){"EXITED $($P.ExitCode)";break}
 if($H -eq [IntPtr]::Zero){$w=$AE::RootElement.FindAll('Children',[System.Windows.Automation.Condition]::TrueCondition)|?{$_.Current.ClassName -eq 'WinUIDesktopWin32WindowClass' -and $_.Current.ProcessId -eq $P.Id}
  if($w){$H=[IntPtr]@($w)[0].Current.NativeWindowHandle;[LB]::ShowWindow($H,4)|Out-Null;[LB]::SetWindowPos($H,[IntPtr]::Zero,0,0,1600,950,0x14)|Out-Null;"window"}}
 else{foreach($r in Get-ChildItem "$global:ShotDir\*.req"){Start-Sleep -Milliseconds 500;Shot $r.BaseName;Remove-Item $r.FullName -Confirm:$false}}
 if((Test-Path "$Commands.log") -and (Select-String -Path "$Commands.log" -Pattern '^END$' -CaseSensitive -Quiet)){"done";break}}
if(!$P.HasExited){$P.Kill()}
Get-Content "$Commands.log" -ErrorAction SilentlyContinue
