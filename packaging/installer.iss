; Installer for Amr's PDF Editor (Inno Setup 6). Built by scripts\package-windows.ps1.
; Installs for the current user, so it needs no administrator rights.
; Uses the same folder and registry keys as scripts\install-windows.ps1, so it
; upgrades a copy installed with that script.
#ifndef AppVersion
  #error Run scripts\package-windows.ps1, which passes AppVersion and Stage
#endif
; The Test* names let a throwaway copy be installed next to the real one.
#ifdef TestBuild
  #define AppName "Amr's PDF Editor (test)"
  #define AppKey "AmrPDFTest"
  #define AppExe "amrpdf-app-test.exe"
  #define Guid "{{0D6D3C0B-7B0E-4C55-9E0B-2B5F0B7E7E57}"
#else
  #define AppName "Amr's PDF Editor"
  #define AppKey "AmrPDF"
  #define AppExe "amrpdf-app.exe"
  #define Guid "{{6B0F4E0A-55C1-4C0B-8E0A-3F7C9A1D2E84}"
#endif
#define ProgId AppKey + ".Document"
#define Url "https://github.com/amrbGitHub/amrs-pdf-editor"

[Setup]
AppId={#Guid}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Amr Belbeisi
AppPublisherURL={#Url}
AppSupportURL={#Url}/issues
AppUpdatesURL={#Url}/releases
VersionInfoVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\{#AppKey}
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no
SetupIconFile={#Repo}\crates\amrpdf-gui\assets\logo.ico
UninstallDisplayIcon={app}\amrpdf.ico
UninstallDisplayName={#AppName}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Out}
OutputBaseFilename={#OutName}

[Tasks]
Name: desktopicon; Description: "Add a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#Stage}\Amr's PDF Editor.exe"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "{#Stage}\amrpdf.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs
Source: "{#Repo}\crates\amrpdf-gui\assets\logo.ico"; DestDir: "{app}"; DestName: "amrpdf.ico"; Flags: ignoreversion
Source: "{#Repo}\crates\amrpdf-gui\assets\pdf-file.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\amrpdf.ico"
Name: "{userdesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\amrpdf.ico"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueData: "PDF Document"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueData: """{app}\pdf-file.ico"""
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\Application"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppName}"
Root: HKCU; Subkey: "Software\Classes\.pdf\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\Applications\{#AppExe}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\{#AppExe}\SupportedTypes"; ValueType: string; ValueName: ".pdf"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\{#AppExe}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKCU; Subkey: "Software\{#AppKey}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\{#AppKey}\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppName}"
Root: HKCU; Subkey: "Software\{#AppKey}\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "A private, offline PDF editor."
Root: HKCU; Subkey: "Software\{#AppKey}\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\amrpdf.ico"""
Root: HKCU; Subkey: "Software\{#AppKey}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pdf"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#AppName}"; ValueData: "Software\{#AppKey}\Capabilities"; Flags: uninsdeletevalue

[Run]
; The in-app updater installs silently and wants the app opened again.
Filename: "{app}\{#AppExe}"; Flags: nowait; Check: Relaunch
Filename: "{app}\{#AppExe}"; Description: "Open {#AppName}"; Flags: nowait postinstall skipifsilent
; Windows only lets the user pick a default app, so open the right Settings page.
Filename: "ms-settings:defaultapps?registeredAppUser={#StringChange(StringChange(AppName, "'", "%27"), " ", "%20")}"; Description: "Choose it as my default PDF app (opens Settings)"; Flags: shellexec nowait postinstall skipifsilent unchecked

#ifndef TestBuild
[UninstallDelete]
Type: files; Name: "{userappdata}\AmrPDF\updates.txt"
Type: files; Name: "{userappdata}\AmrPDF\running.lock"
Type: dirifempty; Name: "{userappdata}\AmrPDF"
#endif

[Code]
function Relaunch: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/RELAUNCH') = 0 then
      Result := True;
end;
