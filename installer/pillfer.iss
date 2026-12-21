#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef PackageDirectory
  #error PackageDirectory is required
#endif

[Setup]
AppId={{675FB21C-95FD-422B-974A-E31A243DACAE}
AppName=Pillfer
AppPublisher=Nhut Khang
AppPublisherURL=https://github.com/mm4you/pillfer
AppSupportURL=https://github.com/mm4you/pillfer/issues
AppUpdatesURL=https://github.com/mm4you/pillfer/releases
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\Pillfer
DefaultGroupName=Pillfer
DisableProgramGroupPage=yes
AllowNoIcons=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
UninstallDisplayIcon={app}\pillfer.exe
AppMutex=pillfer-single-instance
CloseApplications=no
RestartApplications=no
WizardStyle=modern
SetupIconFile=..\crates\island-app\assets\pillfer.ico
OutputBaseFilename=pillfer-setup-x64
Compression=lzma2/fast

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
Name: "startup"; Description: "Start Pillfer when I sign in to Windows"; Flags: unchecked

[Files]
Source: "{#PackageDirectory}\pillfer-win-x64.exe"; DestDir: "{app}"; DestName: "pillfer.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Pillfer"; Filename: "{app}\pillfer.exe"
Name: "{autodesktop}\Pillfer"; Filename: "{app}\pillfer.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Pillfer"; ValueData: """{app}\pillfer.exe"""; Tasks: startup

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  RunEntry: String;
begin
  if (CurUninstallStep = usUninstall) and
    RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Pillfer', RunEntry)
    and (CompareText(RunEntry, '"' + ExpandConstant('{app}\pillfer.exe') + '"') = 0) then
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Pillfer');
end;
