; Trình cài Jayfin cho Windows (Inno Setup 6).
; Build: ISCC.exe /DAppVersion=0.1.0 installer\jayfin.iss  → target\jayfin-windows-v0.1.0-setup.exe
; (scripts\release.ps1 tự gọi). Cài cho từng người dùng vào %LOCALAPPDATA%\Programs\Jayfin, không cần admin,
; nên nút cập nhật trong app vẫn thay được exe.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef ExeDir
  #define ExeDir "..\target\release"
#endif
#ifndef DllDir
  #define DllDir "..\libmpv"
#endif
#ifndef OutDir
  #define OutDir "..\target"
#endif

[Setup]
; Giữ nguyên AppId giữa các bản để cài đè = nâng cấp.
AppId={{6F0B6D2E-3C4A-4E7B-9A51-7A1F3C2E9B40}
AppName=Jayfin
AppVersion={#AppVersion}
AppVerName=Jayfin {#AppVersion}
AppPublisher=bar9ain
AppPublisherURL=https://github.com/bar9ain/jayfin-windows
AppSupportURL=https://github.com/bar9ain/jayfin-windows/issues
AppUpdatesURL=https://github.com/bar9ain/jayfin-windows/releases
VersionInfoVersion={#AppVersion}
VersionInfoDescription=Trình cài Jayfin
DefaultDirName={localappdata}\Programs\Jayfin
DefaultGroupName=Jayfin
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#OutDir}
OutputBaseFilename=jayfin-windows-v{#AppVersion}-setup
SetupIconFile=..\assets\jayfin.ico
UninstallDisplayIcon={app}\jayfin-windows.exe
UninstallDisplayName=Jayfin
WizardStyle=modern
WizardSmallImageFile=..\assets\icon-192.png
Compression=lzma2/ultra64
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
ShowLanguageDialog=no

[Languages]
Name: "vi"; MessagesFile: "compiler:Default.isl,Vietnamese.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#ExeDir}\jayfin-windows.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#DllDir}\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Jayfin"; Filename: "{app}\jayfin-windows.exe"
Name: "{autodesktop}\Jayfin"; Filename: "{app}\jayfin-windows.exe"; Tasks: desktopicon

[Registry]
; jayfin:// và iina:// do app tự đăng ký khi mở (src\link.rs); ở đây chỉ dọn khi gỡ cài.
Root: HKCU; Subkey: "Software\Classes\jayfin"; Flags: uninsdeletekey dontcreatekey

[Run]
Filename: "{app}\jayfin-windows.exe"; Description: "{cm:LaunchProgram,Jayfin}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; File tạm của trình tự cập nhật trong app.
Type: files; Name: "{app}\jayfin-windows.exe.old"
Type: files; Name: "{app}\jayfin-windows.exe.new"

[Code]
// iina:// có thể thuộc app khác: chỉ xoá khi đang trỏ tới Jayfin.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Cmd: String;
begin
  if (CurUninstallStep = usUninstall)
    and RegQueryStringValue(HKCU, 'Software\Classes\iina\shell\open\command', '', Cmd)
    and (Pos('jayfin-windows.exe', Lowercase(Cmd)) > 0) then
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\iina');
end;
