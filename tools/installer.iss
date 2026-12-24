; OY Shot installer (Inno Setup 6). Built by tools\build.cmd.
;
; Per user, without administrator rights: %LOCALAPPDATA%\Programs\OY Shot. An administrator
; install would start the program elevated after setup, and an elevated program cannot drop a
; picture into an ordinary one.
;
; /DTrial: a second product beside the real one, for tools\update_trial.py.

#ifdef Trial
  #define Name "OY Shot Trial"
  #define Id "{{C02FF025-36DC-4137-8526-5255B50FD750}"
#else
  #define Name "OY Shot"
  #define Id "{{8CA8DA87-2C19-445B-BF6A-EAEB7D98D3A6}"
#endif

[Setup]
AppId={#Id}
AppName={#Name}
AppVersion={#AppVersion}
AppVerName={#Name} {#AppVersion}
AppPublisher=Oleksandr Kyrychenko
AppPublisherURL=https://electronic-mars.github.io/
AppSupportURL=https://github.com/electronic-mars/OY-Shot/issues
AppUpdatesURL=https://github.com/electronic-mars/OY-Shot/releases
DefaultDirName={autopf}\{#Name}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#Out}
OutputBaseFilename=OYShot-{#AppVersion}-setup
SetupIconFile=..\assets\oyshot.ico
UninstallDisplayIcon={app}\OYShot.exe
UninstallDisplayName={#Name}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; a running copy is closed for the update (a polite request is not enough for a tray program).
; No AppMutex: a silent setup answers its "close the program" question with Cancel and installs
; nothing, before the program that started it has finished quitting.
CloseApplications=force
; it is started again by the [Run] line below, and only on the update path
RestartApplications=no
MinVersion=10.0.17763
; the language page only when Windows speaks neither (then the first one listed)
ShowLanguageDialog=auto

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "OYShot.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\OYShot.exe"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\OYShot.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\OYShot.exe"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent
; The program updating itself runs this setup silently and quits so its file can be replaced;
; silent skips the line above, and without this one the update would end with the program gone.
; /RELAUNCH=1 is passed only by the program (update.rs), so an administrator's silent install
; still starts nothing.
Filename: "{app}\OYShot.exe"; Parameters: "--tray"; Flags: nowait; Check: StartedByTheProgram

[UninstallRun]
; the running copy leaves, and Windows no longer starts it at sign-in
Filename: "{app}\OYShot.exe"; Parameters: "--unregister"; RunOnceId: "Unregister"; Flags: runhidden waituntilterminated skipifdoesntexist

[Code]
function StartedByTheProgram: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;
