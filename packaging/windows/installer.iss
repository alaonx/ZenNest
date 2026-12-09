#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppName=ZenNest
AppVersion={#AppVersion}
AppPublisher=ZenNest Open Source
AppPublisherURL=https://github.com/alaonx/ZenNest
AppSupportURL=https://github.com/alaonx/ZenNest/issues
AppUpdatesURL=https://github.com/alaonx/ZenNest/releases
DefaultDirName={autopf}\ZenNest
DefaultGroupName=ZenNest
OutputDir=..\..\dist
OutputBaseFilename=zennest-{#AppVersion}-windows-x64-setup
SetupIconFile=..\..\assets\app_icon.ico
UninstallDisplayIcon={app}\zennest.exe
Compression=lzma2/max
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
ChangesAssociations=yes
LicenseFile=..\..\LICENSE

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional icons:"
Name: "context_menu"; Description: "Register Windows right-click menu & 'Open with' for .zennest/.dxf/.dwg & folders"; GroupDescription: "System integration:"
Name: "assoc_zennest"; Description: "Associate .zennest project files with ZenNest"; GroupDescription: "File associations:"

[Files]
Source: "..\..\target\x86_64-pc-windows-msvc\release\zennest.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\ZenNest"; Filename: "{app}\zennest.exe"
Name: "{autodesktop}\ZenNest"; Filename: "{app}\zennest.exe"; Tasks: desktopicon

[Registry]
; .zennest 工程文件关联
Root: HKA; Subkey: "Software\Classes\.zennest"; ValueType: string; ValueName: ""; ValueData: "ZenNest.project"; Flags: uninsdeletevalue; Tasks: assoc_zennest
Root: HKA; Subkey: "Software\Classes\ZenNest.project"; ValueType: string; ValueName: ""; ValueData: "ZenNest Project"; Flags: uninsdeletekey; Tasks: assoc_zennest context_menu
Root: HKA; Subkey: "Software\Classes\ZenNest.project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\zennest.exe"",0"; Tasks: assoc_zennest context_menu
Root: HKA; Subkey: "Software\Classes\ZenNest.project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\zennest.exe"" ""%1"""; Tasks: assoc_zennest context_menu
Root: HKA; Subkey: "Software\Classes\.zennest\OpenWithProgids"; ValueType: string; ValueName: "ZenNest.project"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc_zennest context_menu

; Windows 资源管理器右键菜单（.dxf / .dwg / .zennest / 文件夹）
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.dxf\shell\ZenNest"; ValueType: string; ValueName: ""; ValueData: "用 ZenNest 审图核价"; Flags: uninsdeletekey; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.dxf\shell\ZenNest"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\zennest.exe"",0"; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.dxf\shell\ZenNest\command"; ValueType: string; ValueName: ""; ValueData: """{app}\zennest.exe"" ""%1"""; Tasks: context_menu

Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.dwg\shell\ZenNest"; ValueType: string; ValueName: ""; ValueData: "用 ZenNest 审图核价"; Flags: uninsdeletekey; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.dwg\shell\ZenNest"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\zennest.exe"",0"; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.dwg\shell\ZenNest\command"; ValueType: string; ValueName: ""; ValueData: """{app}\zennest.exe"" ""%1"""; Tasks: context_menu

Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.zennest\shell\ZenNest"; ValueType: string; ValueName: ""; ValueData: "用 ZenNest 打开"; Flags: uninsdeletekey; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.zennest\shell\ZenNest"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\zennest.exe"",0"; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.zennest\shell\ZenNest\command"; ValueType: string; ValueName: ""; ValueData: """{app}\zennest.exe"" ""%1"""; Tasks: context_menu

Root: HKA; Subkey: "Software\Classes\Directory\shell\ZenNest"; ValueType: string; ValueName: ""; ValueData: "用 ZenNest 批量审图核价"; Flags: uninsdeletekey; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\Directory\shell\ZenNest"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\zennest.exe"",0"; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\Directory\shell\ZenNest\command"; ValueType: string; ValueName: ""; ValueData: """{app}\zennest.exe"" ""%1"""; Tasks: context_menu

Root: HKA; Subkey: "Software\Classes\Applications\zennest.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "ZenNest"; Flags: uninsdeletekey; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\Applications\zennest.exe\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\zennest.exe"",0"; Tasks: context_menu
Root: HKA; Subkey: "Software\Classes\Applications\zennest.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\zennest.exe"" ""%1"""; Tasks: context_menu

[Run]
Filename: "{app}\zennest.exe"; Description: "Launch ZenNest"; Flags: nowait postinstall skipifsilent
