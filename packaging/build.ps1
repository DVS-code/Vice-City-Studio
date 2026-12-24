# Builds Vice City Studio and its installer: dist\Vice City Studio Setup.exe
#
#   powershell -ExecutionPolicy Bypass -File packaging\build.ps1 [-SkipTools]
#
# Needs: .NET 8 SDK, Rust (stable), CMake with the MSVC build tools, Python 3.11 with pip (only to fetch the packages).
# -SkipTools uses the Rust tools and the mod loader as they were built last.
param([switch]$SkipTools, [string]$Stage = "$PSScriptRoot\out")
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$cache = "$PSScriptRoot\cache"
New-Item -ItemType Directory -Force $cache, "$root\dist" | Out-Null

function Invoke-Tool([string]$Exe, [string[]]$Arguments, [string]$In = $root) {
    Push-Location $In
    try { & $Exe @Arguments | Out-Host; if ($LASTEXITCODE -ne 0) { throw "$Exe $Arguments failed ($LASTEXITCODE)" } }
    finally { Pop-Location }
}

# 1. the tools; the C++ runtime is linked in, so that nothing else has to be installed
if (-not $SkipTools) {
    # and paths of this PC are kept out of the programs
    $env:CARGO_ENCODED_RUSTFLAGS = "-C", "target-feature=+crt-static", "--remap-path-prefix=$env:USERPROFILE=C:\src" -join [char]0x1f
    Invoke-Tool cargo @('build', '--release') "$root\backend"
    Invoke-Tool cargo @('build', '--release', '-p', 'vicerpf') "$root\third_party\vicerpf"
    $env:CARGO_ENCODED_RUSTFLAGS = $null
    # this one has linker flags of its own (gamelink\.cargo\config.toml), which the variable would replace
    Invoke-Tool cargo @('build', '--release', '--config', "target.x86_64-pc-windows-msvc.rustflags=['--remap-path-prefix=$env:USERPROFILE=C:\src']") "$root\gamelink"
    Invoke-Tool cmake @('-S', '.', '-B', 'build', '-A', 'x64') "$root\modloader"
    Invoke-Tool cmake @('--build', 'build', '--config', 'Release') "$root\modloader"
}

# 2. Python for the save engine: the official embeddable build and the packages it uses
$python = 'python-3.11.9-embed-amd64'
$zip = "$cache\$python.zip"
if (-not (Test-Path $zip)) { Invoke-WebRequest "https://www.python.org/ftp/python/3.11.9/$python.zip" -OutFile $zip -UseBasicParsing }
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne '009D6BF7E3B2DDCA3D784FA09F90FE54336D5B60F0E0F305C37F400BF83CFD3B') { throw "$zip isn't the file python.org published" }
$packages = "$cache\packages-2"
if (-not (Test-Path $packages)) {
    Invoke-Tool python @('-m', 'pip', 'install', '--disable-pip-version-check', '--only-binary=:all:', '--no-compile', '--python-version', '3.11', '--platform', 'win_amd64',
        '--target', $packages, 'cryptography==44.0.3', 'psutil==7.2.2', 'lz4==4.4.5', 'certifi')
}

# 3. the app, into a new folder; "build", because "publish" leaves out the pages (.xbf, .pri) of an app without a package
$run = "$Stage\$(Get-Date -Format yyyyMMdd-HHmmss)"
$app = "$run\app"
Invoke-Tool dotnet @('build', '-c', 'Release', '--nologo', '-v', 'q', '-p:DebugType=none', "-p:PathMap=$root=C:\src", '-o', $app) "$root\app\ViceCityStudio"
if (-not (Test-Path "$app\Vice City Studio.pri") -or -not (Test-Path "$app\Views\ShellPage.xbf")) { throw 'The pages are missing from the build' }
# compiled ahead for x64 (ReadyToRun, which dotnet does for "publish" only), so that less is compiled while the app starts and
# opens its pages. Not Microsoft.Windows.SDK.NET: 30 MB more, and nothing gained
Invoke-Tool dotnet @('restore', '-p:PublishReadyToRun=true', '--nologo', '-v', 'q') "$root\app\ViceCityStudio"
$nuget = $(if ($env:NUGET_PACKAGES) { $env:NUGET_PACKAGES } else { "$env:USERPROFILE\.nuget\packages" })
$crossgen = Get-Item "$nuget\microsoft.netcore.app.crossgen2.win-x64\8.*\tools\crossgen2.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $crossgen) { throw 'The compiler of ReadyToRun was not restored' }
$ahead = "$run\ahead"
New-Item -ItemType Directory $ahead | Out-Null
$names = 'Vice City Studio', 'Microsoft.WinUI', 'WinRT.Runtime', 'Microsoft.InteractiveExperiences.Projection', 'HelixToolkit', 'HelixToolkit.SharpDX.Core', 'HelixToolkit.WinUI',
    'SharpDX', 'SharpDX.D3DCompiler', 'SharpDX.Direct2D1', 'SharpDX.Direct3D11', 'SharpDX.Direct3D9', 'SharpDX.DXGI', 'SharpDX.Mathematics', 'CommunityToolkit.Mvvm', 'WinUIEditorCsWinRT'
foreach ($n in $names) { Invoke-Tool $crossgen.FullName @("$app\$n.dll", '-o', "$ahead\$n.dll", '-r', "$app\*.dll", '--targetos', 'windows', '--targetarch', 'x64', '-O') }
Copy-Item "$ahead\*.dll" $app -Force
Get-ChildItem $app -Recurse -Filter *.pdb | Remove-Item
Expand-Archive $zip "$app\tools\python"
Copy-Item $packages "$app\tools\python\Lib\site-packages" -Recurse
Remove-Item "$app\tools\python\Lib\site-packages\bin" -Recurse
# where the embeddable Python looks for modules
Set-Content "$app\tools\python\python311._pth" "python311.zip`r`n.`r`nLib\site-packages" -Encoding ascii
Copy-Item "$PSScriptRoot\licenses" "$app\licenses" -Recurse

# 4. the uninstaller goes into the payload, the payload into the installer
$setup = "$PSScriptRoot\Setup"
Invoke-Tool dotnet @('build', '-c', 'Release', '--nologo', '-v', 'q', '-o', "$run\uninstall") $setup
Copy-Item "$run\uninstall\Uninstall.exe" $app

# nothing that names the person who builds it goes out, whichever way a path is written
# (the packages' own binaries come as they are from PyPI, and hold the paths of those who built them)
$marks = foreach ($slash in '\', '/') {
    "$slash$env:USERNAME$slash"
    (("$slash$env:USERNAME$slash".ToCharArray() | ForEach-Object { "$_" }) -join "`0")
}
$mine = Get-ChildItem $app -Recurse -File | Where-Object { $_.Name -ne 'names.txt' -and -not ($_.Extension -eq '.pyd' -and $_.FullName -like '*\site-packages\*') } | Where-Object {
    $text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($_.FullName))
    foreach ($m in $marks) { if ($text.IndexOf($m, [StringComparison]::OrdinalIgnoreCase) -ge 0) { $true; break } }
}
if ($mine) { throw "These files hold a path of this PC: $($mine.FullName -join ', ')" }

Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($app, "$run\payload.zip", 'Optimal', $false)
Invoke-Tool dotnet @('build', '-c', 'Release', '--nologo', '-v', 'q', "-p:Payload=$run\payload.zip", '-o', "$run\setup") $setup
Copy-Item "$run\setup\Vice City Studio Setup.exe" "$root\dist" -Force
Get-Item "$root\dist\Vice City Studio Setup.exe" | ForEach-Object { "$($_.FullName)  $([math]::Round($_.Length / 1MB)) MB" }
