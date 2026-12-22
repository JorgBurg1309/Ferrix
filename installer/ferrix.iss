; SPDX-License-Identifier: GPL-3.0-or-later
; Ferrix installer (Inno Setup 6). Build with tools/build_installer.sh, which passes AppVersion.
; Installs per user (no admin rights): program files in %LOCALAPPDATA%\Programs\Ferrix, a Start menu
; entry, and the browser registration (ferrix.exe --register). Uninstalling removes all of that;
; browsing data in %LOCALAPPDATA%\Ferrix is only deleted when the user says so.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#define AppName "Ferrix"
#define AppExe "ferrix.exe"

[Setup]
AppId={{6F3C2B9E-5A41-4C8E-9D27-FE11A7C0B2D4}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Ferrix contributors
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} setup
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
OutputDir=..\dist
OutputBaseFilename=Ferrix-Setup-{#AppVersion}
SetupIconFile=..\assets\logo\ferrix.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
WizardStyle=modern
WizardSizePercent=100
LicenseFile=..\LICENSE
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES"; DestDir: "{app}"; DestName: "THIRD-PARTY-LICENSES.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Comment: "Browse the web with Ferrix"
Name: "{autoprograms}\{#AppName} private window"; Filename: "{app}\{#AppExe}"; Parameters: "--private"; Comment: "Open a private Ferrix window"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
; Register with Windows as a browser (per user), so it can be chosen as the default.
Filename: "{app}\{#AppExe}"; Parameters: "--register"; Flags: runhidden waituntilterminated
; Device sync: let paired phones reach Ferrix on Private networks only, never Public (needs an
; all-users install; a per-user install gets Windows' own question the first time sync listens).
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""Ferrix device sync"" dir=in action=allow program=""{app}\{#AppExe}"" protocol=TCP localport=47600-47609 profile=private"; Flags: runhidden waituntilterminated; Check: IsAdminInstallMode
Filename: "{app}\{#AppExe}"; Description: "Start Ferrix now"; Flags: nowait postinstall skipifsilent
; An update started from Settings (src/update.rs) opens Ferrix again.
Filename: "{app}\{#AppExe}"; Flags: nowait runasoriginaluser; Check: Relaunch

[UninstallRun]
Filename: "{app}\{#AppExe}"; Parameters: "--unregister"; Flags: runhidden waituntilterminated; RunOnceId: "Unregister"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Ferrix device sync"""; Flags: runhidden waituntilterminated; RunOnceId: "SyncFirewall"; Check: IsAdminInstallMode

[Code]
const
  RuntimeClient = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function Relaunch(): Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

function RuntimeVersion(Root: Integer; Key: String): String;
begin
  Result := '';
  if not RegQueryStringValue(Root, Key, 'pv', Result) then Result := '';
  if Result = '0.0.0.0' then Result := '';
end;

{ The WebView2 runtime ships with Windows 11 and current Windows 10; check anyway. }
function HasRuntime(): Boolean;
begin
  Result :=
    (RuntimeVersion(HKLM, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\' + RuntimeClient) <> '') or
    (RuntimeVersion(HKLM, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\' + RuntimeClient) <> '') or
    (RuntimeVersion(HKCU, 'Software\Microsoft\EdgeUpdate\Clients\' + RuntimeClient) <> '');
end;

function InitializeSetup(): Boolean;
var
  Code: Integer;
begin
  Result := True;
  if not HasRuntime() then
  begin
    if SuppressibleMsgBox('Ferrix needs the WebView2 Runtime, which is not installed on this computer.' + #13#10#13#10 +
      'Open the download page now? Install the "Evergreen Bootstrapper", then run this setup again.',
      mbConfirmation, MB_YESNO, IDNO) = IDYES then
      ShellExec('open', 'https://developer.microsoft.com/microsoft-edge/webview2/', '', '', SW_SHOWNORMAL, ewNoWait, Code);
    Result := False;
  end;
end;

{ Browsing data stays unless the user asks to delete it (never in silent uninstalls). }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    DataDir := ExpandConstant('{localappdata}\Ferrix');
    if DirExists(DataDir) and not UninstallSilent() then
      if MsgBox('Also delete your Ferrix browsing data (history, bookmarks, passwords, settings)?',
        mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(DataDir, True, True, True);
  end;
end;
