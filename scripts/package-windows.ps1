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
    $json = (cargo metadata --format-version 1 --locked --filter-platform $triple) -join ''
    if ($LASTEXITCODE) { throw 'cargo metadata failed.' }
    # Windows PowerShell's ConvertFrom-Json refuses JSON this large, so use the parser under it.
    if ($PSVersionTable.PSEdition -eq 'Core') { $meta = $json | ConvertFrom-Json }
    else {
        Add-Type -AssemblyName System.Web.Extensions
        $js = New-Object System.Web.Script.Serialization.JavaScriptSerializer
        $js.MaxJsonLength = [int]::MaxValue; $js.RecursionLimit = 200
        $meta = $js.DeserializeObject($json)
    }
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
    Copy-Item 'LICENSE' (Join-Path $lic 'LICENSE.txt')
    Copy-Item 'crates\amrpdf-core\models\LICENSE.md' (Join-Path $lic 'OCR-models.md')
    Copy-Item 'crates\amrpdf-gui\assets\fonts\OFL.txt' (Join-Path $lic 'Allo-font-OFL.txt')

    # License texts of every Rust crate used, grouped so each text appears once.
    $texts = [ordered]@{}; $noText = @()
    foreach ($p in ($meta.packages | Where-Object { $_.source } | Sort-Object { $_.name })) {
        $id = "$($p.name) $($p.version) ($($p.license))"
        $dir = Split-Path $p.manifest_path
        $files = @(Get-ChildItem $dir -File -Recurse -Depth 3 | Where-Object { $_.Name -match '^(LICEN[SC]E|COPYING|NOTICE|COPYRIGHT|UNLICENSE|OFL|UFL)' -and $_.Extension -notin '.rs', '.py', '.html' })
        if (-not $files) { $noText += "$id  $($p.repository)" }
        foreach ($f in $files) {
            $t = [IO.File]::ReadAllText($f.FullName).Replace("`r`n", "`n").Trim()
            if (-not $texts.Contains($t)) { $texts[$t] = New-Object System.Collections.ArrayList }
            if (-not $texts[$t].Contains($id)) { [void]$texts[$t].Add($id) }
        }
    }
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.Append("Third-party Rust packages used by Amr's PDF Editor, with their license texts.`n")
    foreach ($t in $texts.Keys) { [void]$sb.Append("`n" + ('=' * 78) + "`n" + ($texts[$t] -join "`n") + "`n" + ('-' * 78) + "`n$t`n") }
    if ($noText) { [void]$sb.Append("`n" + ('=' * 78) + "`nThese packages don't include a license file; their stated license applies:`n" + ($noText -join "`n") + "`n") }
    [IO.File]::WriteAllText((Join-Path $lic 'third-party.txt'), $sb.ToString())
    Write-Host "Licenses: $($texts.Count) texts, $($noText.Count) packages without a file"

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
