[Setup]
AppId={{FC732C54-7A43-4D0A-A46E-27BA576F265D}
AppName=Window Transcriber
AppVersion=0.1.1
DefaultDirName={localappdata}\Programs\Window Transcriber
DefaultGroupName=Window Transcriber
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.20348
OutputDir=..\dist
OutputBaseFilename=WindowTranscriber-Streaming-Setup
Compression=lzma2/fast
SolidCompression=no
CloseApplications=no
DisableProgramGroupPage=yes
AllowNoIcons=yes
UninstallDisplayIcon={app}\WindowTranscriber.exe
WizardStyle=modern

[Files]
Source: "..\portable-streaming\WindowTranscriber.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\portable-streaming\ggml-base.bin"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\portable-streaming\engine\*.dll"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\WHISPER-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\portable-streaming\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{group}\Window Transcriber"; Filename: "{app}\WindowTranscriber.exe"
Name: "{group}\Uninstall Window Transcriber"; Filename: "{uninstallexe}"
