# Collects the licenses that must travel with the programs: this project's own,
# the OCR models, the font, and every Rust crate built in.
# Works in Windows PowerShell and in PowerShell 7 on any system.
param([Parameter(Mandatory)][string]$Target, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
New-Item -ItemType Directory -Force $Out | Out-Null
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $Out 'LICENSE.txt')
Copy-Item (Join-Path $root 'crates/amrpdf-core/models/LICENSE.md') (Join-Path $Out 'OCR-models.md')
Copy-Item (Join-Path $root 'crates/amrpdf-gui/assets/fonts/OFL.txt') (Join-Path $Out 'Allo-font-OFL.txt')

$json = (cargo metadata --format-version 1 --locked --filter-platform $Target --manifest-path (Join-Path $root 'Cargo.toml')) -join ''
if ($LASTEXITCODE) { throw 'cargo metadata failed.' }
# Windows PowerShell's ConvertFrom-Json refuses JSON this large, so use the parser under it.
if ($PSVersionTable.PSEdition -eq 'Core') { $meta = $json | ConvertFrom-Json }
else {
    Add-Type -AssemblyName System.Web.Extensions
    $js = New-Object System.Web.Script.Serialization.JavaScriptSerializer
    $js.MaxJsonLength = [int]::MaxValue; $js.RecursionLimit = 200
    $meta = $js.DeserializeObject($json)
}

# Grouped so each text appears once.
$texts = [ordered]@{}; $noText = @()
foreach ($p in ($meta.packages | Where-Object { $_.source } | Sort-Object { $_.name })) {
    $id = "$($p.name) $($p.version) ($($p.license))"
    $files = @(Get-ChildItem (Split-Path $p.manifest_path) -File -Recurse -Depth 3 | Where-Object { $_.Name -match '^(LICEN[SC]E|COPYING|NOTICE|COPYRIGHT|UNLICENSE|OFL|UFL)' -and $_.Extension -notin '.rs', '.py', '.html' })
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
[IO.File]::WriteAllText((Join-Path (Resolve-Path $Out).Path 'third-party.txt'), $sb.ToString())
Write-Host "Licenses: $($texts.Count) texts, $($noText.Count) packages without a file"
