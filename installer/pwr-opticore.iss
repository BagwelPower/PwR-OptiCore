; Inno Setup 6 script for PwR OptiCore.
; Built in CI:  iscc /DAppVersion=1.0.0 /DSourceDir=..\target\release installer\pwr-opticore.iss
; The application name comes from opticore-core's APP_NAME; CI passes it as
; /DAppName so this file does not have to repeat it.

#ifndef AppName
  #error "Pass /DAppName=... (opticore_core::APP_NAME)"
#endif
#ifndef AppVersion
  #error "Pass /DAppVersion=..."
#endif
#ifndef SourceDir
  #define SourceDir "..\target\release"
#endif

[Setup]
; Never change AppId: it identifies the installation for upgrades.
AppId={{8F3C2B71-4D2A-4E1B-9C59-0B5E2E7A6D10}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppName}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; The app changes system settings and the scheduled maintenance task must
; live in a folder only administrators can write to: install per machine.
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 1607 (build 14393) or later.
MinVersion=10.0.14393
OutputDir=..\dist
OutputBaseFilename=PwR-OptiCore-{#AppVersion}-setup
SetupIconFile=..\crates\opticore-app\res\icon.ico
UninstallDisplayIcon={app}\pwr-opticore.exe
UninstallDisplayName={#AppName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; Close a running copy (Restart Manager) so files can be replaced/removed.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
tr.AskRevert=Kaldırmadan önce bu uygulamanın yaptığı tüm değişiklikler geri alınsın mı?%n%nEvet (önerilir): ayarlar, başlangıç öğeleri, güç planı ve diğer değişiklikler önceki değerlerine döner.%nHayır: değişiklikler olduğu gibi kalır.%n%nTemizlik ve kaldırılan uygulamalar geri alınamaz.
en.AskRevert=Undo every change made by this application before uninstalling?%n%nYes (recommended): settings, startup items, power plan and other changes go back to their previous values.%nNo: the changes stay as they are.%n%nCleanup and removed apps cannot be undone.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\pwr-opticore.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\pwr-opticore-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; DestName: "README.txt"; Flags: ignoreversion
Source: "..\CHANGELOG.md"; DestDir: "{app}"; DestName: "CHANGELOG.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\pwr-opticore.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\pwr-opticore.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\pwr-opticore.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent shellexec

[UninstallRun]
; Always remove the weekly maintenance task (it would point to a deleted
; program). Exit codes are ignored: "not applied" is fine.
Filename: "{app}\pwr-opticore-cli.exe"; Parameters: "revert maintenance.weekly_cleanup"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveMaintenanceTask"
; Optionally undo everything (asked in InitializeUninstall below).
Filename: "{app}\pwr-opticore-cli.exe"; Parameters: "revert --all --yes"; Flags: runhidden waituntilterminated; RunOnceId: "RevertAll"; Check: ShouldRevertAll

[Code]
var
  RevertAll: Boolean;

function InitializeUninstall(): Boolean;
begin
  RevertAll := False;
  if not UninstallSilent then
    RevertAll := MsgBox(CustomMessage('AskRevert'), mbConfirmation, MB_YESNO or MB_DEFBUTTON1) = IDYES;
  Result := True;
end;

function ShouldRevertAll(): Boolean;
begin
  Result := RevertAll;
end;
