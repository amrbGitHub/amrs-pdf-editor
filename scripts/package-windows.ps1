# Builds the Windows downloads into dist\: a portable zip and an installer.
# Usage:  powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1 [-SkipBuild] [-SkipInstaller] [-TestBuild]
# The installer needs Inno Setup 6 (https://jrsoftware.org/isinfo.php).
# -TestBuild makes an installer whose copy sits next to the real one.
param([switch]$SkipBuild, [switch]$SkipInstaller, [switch]$TestBuild, [string]$Iscc)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$triple = 'x86_64-pc-windows-msvc'
Push-Location $root
try {
    if (-not $SkipBuild) {
        cargo build --release --locked -p amrpdf-gui -p amrpdf-cli
        if ($LASTEXITCODE) { throw 'Build failed.' }
    }
    # Windows PowerShell can't parse cargo's full output, so ask for the short one.
    $meta = (cargo metadata --format-version 1 --locked --no-deps) -join '' | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'cargo metadata failed.' }
    $version = ($meta.packages | Where-Object { $_.name -eq 'amrpdf-gui' }).version
    $release = Join-Path $meta.target_directory 'release'
    $dist = Join-Path $root 'dist'
    $base = "AmrsPDFEditor-$version"
    $stage = Join-Path $dist "$base-portable"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    $lic = Join-Path $stage 'licenses'
    New-Item -ItemType Directory -Force $lic, (Join-Path $stage 'models') | Out-Null

    Copy-Item (Join-Path $release 'amrpdf-app.exe') (Join-Path $stage "Amr's PDF Editor.exe")
    Copy-Item (Join-Path $release 'amrpdf.exe') $stage
    Copy-Item 'packaging\portable-readme.txt' (Join-Path $stage 'README.txt')
    Copy-Item 'packaging\models-readme.txt' (Join-Path $stage 'models\README.txt')

    & (Join-Path $PSScriptRoot 'licenses.ps1') -Target $triple -Out $lic

    $out = @()
    if (-not $TestBuild) {
        $zip = Join-Path $dist "$base-portable.zip"
        if (Test-Path $zip) { Remove-Item -Force $zip }
        Compress-Archive -Path $stage -DestinationPath $zip
        $out += $zip
    }
    if (-not $SkipInstaller) {
        if (-not $Iscc) {
            $Iscc = @((Get-Command iscc -ErrorAction SilentlyContinue).Source, "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
                Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
        }
        if (-not $Iscc) { throw 'Inno Setup 6 not found. Install it, or pass -SkipInstaller.' }
        $outName = if ($TestBuild) { "$base-setup-test" } else { "$base-setup" }
        $a = @("/DAppVersion=$version", "/DRepo=$root", "/DStage=$stage", "/DOut=$dist", "/DOutName=$outName", '/Qp')
        if ($TestBuild) { $a += '/DTestBuild' }
        & $Iscc @a 'packaging\installer.iss'
        if ($LASTEXITCODE) { throw 'Building the installer failed.' }
        $out += Join-Path $dist "$outName.exe"
    }
    if (-not $TestBuild) {
        $sums = $out | ForEach-Object { "$((Get-FileHash $_ -Algorithm SHA256).Hash.ToLower())  $(Split-Path $_ -Leaf)" }
        [IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), ($sums -join "`n") + "`n")
    }
    $out | ForEach-Object { '{0}  {1:N1} MB' -f $_, ((Get-Item $_).Length / 1MB) }
}
finally { Pop-Location }
