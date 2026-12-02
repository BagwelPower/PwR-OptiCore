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
LicenseFile=..\LICENSE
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
tr.RevertFailed=Değişiklikler geri alınamadı (kod %1).%n%nUygulama açıksa kapatın ve Yeniden Dene'ye basın. İptal: kaldırma durdurulur, hiçbir şey silinmez.
en.RevertFailed=The changes could not be undone (code %1).%n%nIf the application is open, close it and press Retry. Cancel stops the uninstall; nothing is removed.
en.AskRevert=Undo every change made by this application before uninstalling?%n%nYes (recommended): settings, startup items, power plan and other changes go back to their previous values.%nNo: the changes stay as they are.%n%nCleanup and removed apps cannot be undone.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\pwr-opticore.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\pwr-opticore-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; DestName: "README.txt"; Flags: ignoreversion
Source: "..\CHANGELOG.md"; DestDir: "{app}"; DestName: "CHANGELOG.txt"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\pwr-opticore.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\pwr-opticore.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\pwr-opticore.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent shellexec

[UninstallRun]
; Always remove the weekly maintenance task (it would point to a deleted
; program). Exit codes are ignored: "not applied" is fine.
Filename: "{app}\pwr-opticore-cli.exe"; Parameters: "revert maintenance.weekly_cleanup --yes"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveMaintenanceTask"

[Code]
// Undo everything before any file is removed, and check that it worked:
// the CLI refuses while the app is open (exit code 4), and a silent failure
// would leave changes behind with no program to undo them.
function InitializeUninstall(): Boolean;
var
  Code: Integer;
begin
  Result := True;
  if UninstallSilent then
    exit;
  if MsgBox(CustomMessage('AskRevert'), mbConfirmation, MB_YESNO or MB_DEFBUTTON1) <> IDYES then
    exit;
  while True do
  begin
    if not Exec(ExpandConstant('{app}\pwr-opticore-cli.exe'), 'revert --all --yes', '',
                SW_HIDE, ewWaitUntilTerminated, Code) then
      Code := -1;
    if Code = 0 then
      exit;
    if MsgBox(FmtMessage(CustomMessage('RevertFailed'), [IntToStr(Code)]), mbError, MB_RETRYCANCEL) = IDCANCEL then
    begin
      Result := False;
      exit;
    end;
  end;
end;
