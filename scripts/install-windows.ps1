# Installs Amr's PDF Editor for the current user and registers it as a PDF app.
# Usage:  powershell -ExecutionPolicy Bypass -File scripts\install-windows.ps1 [-Exe path\to\amrpdf-app.exe] [-Uninstall]
# Windows does not let programs make themselves the default; the script opens
# Settings on this app's page, where one click on "Set default" finishes it.
param([string]$Exe, [switch]$Uninstall, [switch]$NoSettings)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$name = "Amr's PDF Editor"
$progId = 'AmrPDF.Document'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\AmrPDF'
$hkcu = [Microsoft.Win32.Registry]::CurrentUser

if ($Uninstall) {
    foreach ($k in "Software\Classes\$progId", 'Software\Classes\Applications\amrpdf-app.exe', 'Software\AmrPDF') {
        $hkcu.DeleteSubKeyTree($k, $false)
    }
    $k = $hkcu.OpenSubKey('Software\Classes\.pdf\OpenWithProgids', $true); if ($k) { $k.DeleteValue($progId, $false) }
    $k = $hkcu.OpenSubKey('Software\RegisteredApplications', $true); if ($k) { $k.DeleteValue($name, $false) }
    Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
    Remove-Item -Force (Join-Path ([Environment]::GetFolderPath('Programs')) "$name.lnk") -ErrorAction SilentlyContinue
    Write-Host "Removed $name."
    return
}

if (-not $Exe) {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $Exe = Join-Path $target 'release\amrpdf-app.exe'
}
if (-not (Test-Path $Exe)) { throw "App not found at $Exe. Build it first: cargo build --release -p amrpdf-gui" }

New-Item -ItemType Directory -Force $dir | Out-Null
$app = Join-Path $dir 'amrpdf-app.exe'
$ico = Join-Path $dir 'amrpdf.ico'
$fileIco = Join-Path $dir 'pdf-file.ico'
Copy-Item $Exe $app -Force
$cli = Join-Path (Split-Path $Exe) 'amrpdf.exe'
if (Test-Path $cli) { Copy-Item $cli (Join-Path $dir 'amrpdf.exe') -Force }
Copy-Item (Join-Path $root 'crates\amrpdf-gui\assets\logo.ico') $ico -Force
Copy-Item (Join-Path $root 'crates\amrpdf-gui\assets\pdf-file.ico') $fileIco -Force

function Set-Reg([string]$path, [string]$value, [string]$data) {
    $k = $hkcu.CreateSubKey($path); $k.SetValue($value, $data); $k.Close()
}
$open = "`"$app`" `"%1`""
Set-Reg "Software\Classes\$progId" '' 'PDF Document'
Set-Reg "Software\Classes\$progId\DefaultIcon" '' "`"$fileIco`""
Set-Reg "Software\Classes\$progId\shell\open\command" '' $open
Set-Reg "Software\Classes\$progId\Application" 'ApplicationName' $name
Set-Reg 'Software\Classes\.pdf\OpenWithProgids' $progId ''
Set-Reg 'Software\Classes\Applications\amrpdf-app.exe' 'FriendlyAppName' $name
Set-Reg 'Software\Classes\Applications\amrpdf-app.exe\SupportedTypes' '.pdf' ''
Set-Reg 'Software\Classes\Applications\amrpdf-app.exe\shell\open\command' '' $open
Set-Reg 'Software\AmrPDF\Capabilities' 'ApplicationName' $name
Set-Reg 'Software\AmrPDF\Capabilities' 'ApplicationDescription' 'A private, offline PDF editor.'
Set-Reg 'Software\AmrPDF\Capabilities' 'ApplicationIcon' "`"$ico`""
Set-Reg 'Software\AmrPDF\Capabilities\FileAssociations' '.pdf' $progId
Set-Reg 'Software\RegisteredApplications' $name 'Software\AmrPDF\Capabilities'

$shell = New-Object -ComObject WScript.Shell
$lnk = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) "$name.lnk"))
$lnk.TargetPath = $app; $lnk.IconLocation = $ico; $lnk.Save()

# Tell Explorer that file icons changed.
try { & (Join-Path $env:WINDIR 'System32\ie4uinit.exe') -show } catch { }

Write-Host "Installed $name to $dir"
if (-not $NoSettings) { Write-Host 'Opening Settings: click "Set default" next to .pdf to finish.'; Start-Process ("ms-settings:defaultapps?registeredAppUser=" + [uri]::EscapeDataString($name)) }
