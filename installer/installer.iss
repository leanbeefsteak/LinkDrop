; Inno Setup script for Link Drop, used by build_windows.ps1
#ifndef AppVersion
  #define AppVersion "2.0.0"
#endif
; DAWs only look here for VST3 plugins. The standalone app looks here too, for the parts they share.
#ifndef Vst3Dir
  #define Vst3Dir "{commoncf64}\VST3"
#endif
#ifndef Privileges
  #define Privileges "admin"
#endif

[Setup]
; Never change this id after a release: it is how a later installer finds this install.
AppId={{4EFCEAC1-2716-40E8-BA5E-EDA199FA84BF}
AppName=Link Drop
AppVersion={#AppVersion}
AppPublisher=LeanBeefSteak
DefaultDirName={autopf}\Link Drop
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=Link-Drop-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
#if Ver >= 0x06030000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#else
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
#endif
PrivilegesRequired={#Privileges}
LicenseFile=..\LICENSE
WizardStyle=modern
SetupIconFile=..\logo\icon.ico
WizardSmallImageFile=..\logo\installer.bmp
; Also notice a DAW that has the plugin open, and ask to close it, instead of stopping halfway.
CloseApplicationsFilter=*.exe,*.dll,*.chm,*.vst3
UninstallDisplayIcon={app}\Link Drop.exe
; The uninstaller clears the current person's downloaded yt-dlp.
UsedUserAreasWarning=no

[Messages]
FinishedLabel=Restart your DAW, or rescan its plugins, and add Link Drop to any audio track.%n%nThe Start menu also has a standalone Link Drop, for DAWs that can't load VST3 plugins.

[InstallDelete]
; Start clean, so files from an older version can't mix with these.
Type: filesandordirs; Name: "{#Vst3Dir}\Link Drop.vst3"

[Files]
Source: "..\build\stage\Link Drop.vst3\*"; DestDir: "{#Vst3Dir}\Link Drop.vst3"; Flags: recursesubdirs ignoreversion
Source: "..\build\stage\Link Drop.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Link Drop"; Filename: "{app}\Link Drop.exe"

[UninstallDelete]
; Never the person's own WAVs, which are in Music\Link Drop.
Type: filesandordirs; Name: "{#Vst3Dir}\Link Drop.vst3"
Type: filesandordirs; Name: "{userappdata}\Link Drop\yt-dlp"
Type: files; Name: "{userappdata}\Link Drop\grab.py"
Type: files; Name: "{userappdata}\Link Drop\glitches off"
; Left behind by version 1
Type: files; Name: "{userappdata}\Link Drop\Link Drop.settings"
