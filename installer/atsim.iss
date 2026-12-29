; Скрипт установщика ATSim для Inno Setup 6.6+ / 7.x
; Сборка: installer\build.ps1  (или ISCC.exe /DAppVersion=0.1.N installer\atsim.iss)
;
; Версия: старшие цифры (major.minor) задаются в Cargo.toml и не меняются,
; третья цифра — номер сборки. build.ps1 передаёт её через /DAppVersion=...
; (либо переменная среды ATSIM_VERSION).

#define AppName "ATSim"
#ifndef AppVersion
  #define AppVersion GetEnv("ATSIM_VERSION")
#endif
#if AppVersion == ""
  #error "Не задана версия: передайте /DAppVersion=0.1.N или переменную среды ATSIM_VERSION"
#endif
#define AppPublisher "ATSim"
#define AppExeName "atsim.exe"
#define AppExePath "..\target\release\atsim.exe"
#define AppIcon "..\assets\atsim.ico"
#define AppLicense "..\LICENSE"
#define AppReadme "..\README.md"

#if !FileExists(AppExePath)
  #error "Не найден ..\target\release\atsim.exe — сначала выполните: cargo build --release"
#endif
#if !FileExists(AppIcon)
  #error "Не найден ..\assets\atsim.ico — выполните: installer\make_assets.ps1"
#endif

[Setup]
; Уникальный идентификатор приложения (не менять между версиями)
AppId={{8F3C2A64-5B1E-4C7D-9A62-3E7D1B9C4F10}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppCopyright=MIT License
VersionInfoVersion={#AppVersion}.0
VersionInfoCompany={#AppPublisher}
VersionInfoDescription={#AppName} — установщик
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#AppVersion}
VersionInfoTextVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
AllowNoIcons=yes
DisableProgramGroupPage=yes
; Установка для текущего пользователя без запроса прав администратора
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename={#AppName}-{#AppVersion}-setup
SetupIconFile={#AppIcon}
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName} {#AppVersion}
LicenseFile={#AppLicense}
WizardStyle=modern
DisableWelcomePage=no
WizardImageFile=wizard-large.png
WizardSmallImageFile=wizard-small.png
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
ShowLanguageDialog=auto

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#AppExePath}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppReadme}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppLicense}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\*.png"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\firmware\examples\src\*.c"; DestDir: "{app}\firmware\examples\src"; Flags: ignoreversion
Source: "..\firmware\examples\*.hex"; DestDir: "{app}\firmware\examples"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Comment: "Отладчик и симулятор схем для AVR"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Comment: "Отладчик и симулятор схем для AVR"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
