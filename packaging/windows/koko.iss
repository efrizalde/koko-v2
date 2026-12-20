; Koko for Windows: unsigned per-user installer (Inno Setup 6).
;
; Wraps the single-file koko.exe (plan + koko_logic.dll + Geist
; fonts bundled inside it, scripts/bundle-windows-exe.py) so the
; tester double-clicks koko-setup.exe, clicks through, and gets a
; Start Menu entry -- no terminal, no environment variables, no
; admin prompt (PrivilegesRequired=lowest, installs under
; %LOCALAPPDATA%\Programs\Koko).
;
; Unsigned on purpose: there is no code-signing certificate yet
; (Grope decision, docs/release-checklist.md). Windows SmartScreen
; will warn about an unknown publisher; that is expected and must
; not be papered over with a self-signed certificate.
;
; Build (CI does this in .github/workflows/mvp-build.yml):
;   ISCC.exe /DKokoExe=<path to koko.exe> /DOutputDir=<dir> ^
;     /DKokoVersion=0.1.0 /DKokoVersionInfo=0.1.0.0 koko.iss
; Silent install:   koko-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
; Silent uninstall: %LOCALAPPDATA%\Programs\Koko\unins000.exe /VERYSILENT ...

#ifndef KokoExe
  #define KokoExe "koko.exe"
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif
#ifndef KokoVersion
  #define KokoVersion "0.1.0"
#endif
#ifndef KokoVersionInfo
  #define KokoVersionInfo "0.1.0.0"
#endif

[Setup]
; Stable AppId: upgrades/uninstall find the same per-user install.
AppId={{E283D6EC-F366-499B-B267-494FB25981BF}
AppName=Koko
AppVersion={#KokoVersion}
AppPublisher=Koko (unsigned dev build)
VersionInfoVersion={#KokoVersionInfo}
VersionInfoProductName=Koko
VersionInfoDescription=Koko for Windows (unsigned dev build)
DefaultDirName={localappdata}\Programs\Koko
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#OutputDir}
OutputBaseFilename=koko-setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayName=Koko
UninstallDisplayIcon={app}\koko.exe
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#KokoExe}"; DestDir: "{app}"; DestName: "koko.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Koko"; Filename: "{app}\koko.exe"; WorkingDir: "{app}"
Name: "{autoprograms}\Uninstall Koko"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Koko"; Filename: "{app}\koko.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\koko.exe"; Description: "Launch Koko"; Flags: nowait postinstall skipifsilent unchecked
