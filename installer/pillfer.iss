#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef PackageDirectory
  #error PackageDirectory is required
#endif

#ifdef TestInstance
  #define StartupKey "Software\" + TestInstance
  #define ProgramsDir "{app}\Test Programs"
  #define DesktopDir "{app}\Test Desktop"
#else
  #define StartupKey "Software\Microsoft\Windows\CurrentVersion\Run"
  #define ProgramsDir "{autoprograms}"
  #define DesktopDir "{autodesktop}"
#endif

[Setup]
#ifdef TestInstance
AppId={#TestInstance}
AppMutex={#TestInstance}
DefaultDirName={localappdata}\{#TestInstance}
#else
AppId={{675FB21C-95FD-422B-974A-E31A243DACAE}
AppMutex=pillfer-single-instance
DefaultDirName={localappdata}\Programs\Pillfer
#endif
AppName=Pillfer
AppPublisher=Nhut Khang
AppPublisherURL=https://github.com/mm4you/pillfer
AppSupportURL=https://github.com/mm4you/pillfer/issues
AppUpdatesURL=https://github.com/mm4you/pillfer/releases
AppVersion={#AppVersion}
DefaultGroupName=Pillfer
DisableProgramGroupPage=yes
AllowNoIcons=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
UninstallDisplayIcon={app}\pillfer.exe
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
Name: "{#ProgramsDir}\Pillfer"; Filename: "{app}\pillfer.exe"
Name: "{#DesktopDir}\Pillfer"; Filename: "{app}\pillfer.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "{#StartupKey}"; ValueType: string; ValueName: "Pillfer"; ValueData: """{app}\pillfer.exe"""; Tasks: startup

[Code]
function OwnsStartup(const Dir: String): Boolean;
var
  RunEntry: String;
begin
  Result := RegQueryStringValue(HKCU, '{#StartupKey}', 'Pillfer', RunEntry)
    and (CompareText(RunEntry, '"' + AddBackslash(Dir) + 'pillfer.exe' + '"') = 0);
end;

var
  StartupTaskDir: String;

procedure CurPageChanged(CurPageID: Integer);
var
  I: Integer;
  Arg: String;
begin
  if CurPageID <> wpSelectTasks then Exit;
  { Going back in the wizard must preserve the user's explicit choice. }
  if CompareText(StartupTaskDir, WizardDirValue) = 0 then Exit;
  StartupTaskDir := WizardDirValue;
  { A saved installer task can be stale after a change in the app. }
  for I := 1 to ParamCount do
  begin
    Arg := Lowercase(ParamStr(I));
    if (Pos('/tasks=', Arg) = 1) or (Pos('/loadinf=', Arg) = 1) or
       ((Pos('/mergetasks=', Arg) = 1) and (Pos('startup', Arg) > 0)) then
      Exit;
  end;
  if OwnsStartup(WizardDirValue) then
    WizardSelectTasks('startup')
  else
    WizardSelectTasks('!startup');
end;

procedure RemoveOwnStartup;
begin
  if OwnsStartup(ExpandConstant('{app}')) then
    RegDeleteValue(HKCU, '{#StartupKey}', 'Pillfer');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and not WizardIsTaskSelected('startup') then
    RemoveOwnStartup;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RemoveOwnStartup;
end;
