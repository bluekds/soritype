; soritype installer (Inno Setup 6). Build with installer\build.ps1 - it passes AppVersion, ModelsDir, OutDir.
; Per-user install (no admin): %LOCALAPPDATA%\Programs\soritype. The models are inside the installer;
; Python and the packages are downloaded at the end of the install by setup.ps1 (internet needed, a few minutes).
; /DUpdate builds the update installer instead: code only (no models, ~4 MB), refuses to run unless soritype is
; already installed, updates that folder in place and leaves the user's choices (autostart, shortcuts) alone.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef ModelsDir
  #define ModelsDir "..\models"
#endif
#ifndef OutDir
  #define OutDir "out"
#endif
#define AppGuid "6C1E2B7A-4F0D-4C8E-9B3A-50524F494E54"

[Setup]
AppId={{{#AppGuid}}
AppName=soritype
AppVersion={#AppVersion}
AppVerName=soritype {#AppVersion}
AppPublisher=soritype
AppPublisherURL=https://github.com/bluekds/soritype
DefaultDirName={localappdata}\Programs\soritype
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutDir}
#ifdef Update
OutputBaseFilename=soritype-update-{#AppVersion}
#else
OutputBaseFilename=soritype-setup-{#AppVersion}
#endif
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\assets\icon.ico
UninstallDisplayName=soritype 받아쓰기
WizardStyle=modern
; the ONNX weights barely compress: fast LZMA keeps build and install quick
Compression=lzma2/fast
SolidCompression=no
; RedirectionGuard (on by default since Inno 6.5) is inherited by setup.ps1 and blocks the junction uv makes in
; .python (os error 448). It guards elevated installers against junctions planted by other users; this one is
; per-user, never elevated, and writes only under the user's own LocalAppData, so there is nothing to escalate.
RedirectionGuard=no
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"

#ifndef Update
[Tasks]
Name: "autostart"; Description: "Windows 시작 시 자동 실행"
Name: "desktopicon"; Description: "바탕 화면 바로 가기 만들기"; Flags: unchecked
#endif

[Files]
Source: "..\*.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\setup.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\setup.cmd"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\run.cmd"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\run_dictate.cmd"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\_python.cmd"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\requirements.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "python-notices.md"; DestDir: "{app}"; DestName: "THIRD_PARTY_NOTICES.md"; Flags: ignoreversion
; the user's own dictionary survives upgrades
Source: "..\replacements.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "..\assets\*.png"; DestDir: "{app}\assets"; Flags: ignoreversion
Source: "..\assets\icon.ico"; DestDir: "{app}\assets"; Flags: ignoreversion
Source: "..\models\silero_vad.onnx"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "..\models\SILERO_VAD_LICENSE.txt"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "..\models\COHERE_MODEL_LICENSE.txt"; DestDir: "{app}\models"; Flags: ignoreversion
#ifndef Update
; CPU model always (also the fallback when CUDA cannot load); GPU model only with an NVIDIA GPU
Source: "{#ModelsDir}\int8\*"; DestDir: "{app}\models\int8"; Flags: ignoreversion
Source: "{#ModelsDir}\gpu_int8\*"; DestDir: "{app}\models\gpu_int8"; Flags: ignoreversion; Check: HasNvidia
#endif

[Registry]
; created by the app / setup.ps1 (it holds the Python path, only known after setup.ps1); removed on uninstall
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "soritype"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\soritype 받아쓰기.lnk"; Description: "지금 실행"; Flags: shellexec postinstall nowait skipifsilent skipifdoesntexist

[UninstallDelete]
Type: filesandordirs; Name: "{app}\.venv"
Type: filesandordirs; Name: "{app}\.python"
Type: filesandordirs; Name: "{app}\.tools"
Type: filesandordirs; Name: "{app}\.cache"
Type: filesandordirs; Name: "{app}\__pycache__"
Type: files; Name: "{app}\setup.log"
Type: files; Name: "{app}\settings.json"
Type: files; Name: "{app}\settings.json.tmp"
Type: files; Name: "{app}\soritype 받아쓰기.lnk"
Type: files; Name: "{userprograms}\soritype 받아쓰기.lnk"
Type: files; Name: "{userdesktop}\soritype 받아쓰기.lnk"
; models replaced by setup.cmd -ModelRepo (or a zip) hold files Setup did not install, e.g. SOURCE.txt
Type: filesandordirs; Name: "{app}\models\gpu_int8"
Type: filesandordirs; Name: "{app}\models\int8"
Type: dirifempty; Name: "{app}\models"
Type: dirifempty; Name: "{app}"

[Code]
{ Setup itself is a 32-bit program: use the 64-bit PowerShell / System32, or nvidia-smi is invisible to setup.ps1 }
function PowerShellExe: String;
begin
  if IsWin64 then
    Result := ExpandConstant('{sysnative}\WindowsPowerShell\v1.0\powershell.exe')
  else
    Result := ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe');
end;

function HasNvidia: Boolean;
begin
  if IsWin64 then
    Result := FileExists(ExpandConstant('{sysnative}\nvidia-smi.exe'))
  else
    Result := FileExists(ExpandConstant('{sys}\nvidia-smi.exe'));
end;

{ stop a running soritype from this folder before files are replaced / removed }
procedure StopApp;
var
  rc: Integer;
begin
  if FileExists(ExpandConstant('{app}\setup.ps1')) then
    Exec(PowerShellExe, '-NoProfile -ExecutionPolicy Bypass -File "' + ExpandConstant('{app}\setup.ps1') + '" -Stop',
         '', SW_HIDE, ewWaitUntilTerminated, rc);
end;

#ifdef Update
{ the update has no models: it only makes sense on top of an existing install }
function InitializeSetup: Boolean;
var
  dir: String;
begin
  Result := RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#AppGuid}}_is1',
                                'InstallLocation', dir) and FileExists(AddBackslash(dir) + 'models\int8\encoder.onnx');
  if not Result then
    SuppressibleMsgBox('soritype 가 설치되어 있지 않습니다.' + #13#10 +
      '이 파일은 업데이트용입니다. 먼저 전체 설치 파일(soritype-setup-<버전>.exe)로 설치하세요.',
      mbInformation, MB_OK, IDOK);
end;
#endif

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopApp;
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  rc: Integer;
  args: String;
  ok: Boolean;
begin
  if CurStep = ssPostInstall then
  begin
    args := '-NoProfile -ExecutionPolicy Bypass -File "' + ExpandConstant('{app}\setup.ps1') + '" -StartMenu' +
            ' -Log "' + ExpandConstant('{app}\setup.log') + '"';
#ifndef Update
    if WizardIsTaskSelected('autostart') then
      args := args + ' -Autostart';
    if WizardIsTaskSelected('desktopicon') then
      args := args + ' -Desktop';
#endif
    WizardForm.StatusLabel.Caption := 'Python과 패키지를 확인·설치하는 중입니다. 처음 설치는 몇 분 걸립니다…';
    ok := Exec(PowerShellExe, args, ExpandConstant('{app}'), SW_SHOW, ewWaitUntilTerminated, rc) and (rc = 0);
    if not ok then
      SuppressibleMsgBox('설치 마무리(Python·패키지 설치)에 실패했습니다. 오류 코드 ' + IntToStr(rc) + '.' + #13#10 +
        '인터넷 연결을 확인한 뒤 설치 폴더의 setup.cmd 를 다시 실행하세요. 기록: setup.log' + #13#10 +
        ExpandConstant('{app}'),
        mbError, MB_OK, IDOK);
    { started by soritype's own 업데이트 button (it quit for this): start it again, also after a failed step
      above (the code is in place; the packages it had are usually still there) }
    if ExpandConstant('{param:relaunch|0}') = '1' then
      if not ShellExec('', ExpandConstant('{app}\soritype 받아쓰기.lnk'), '', '', SW_SHOWNORMAL, ewNoWait, rc) then
        SuppressibleMsgBox('soritype 을 다시 켜지 못했습니다. 시작 메뉴의 soritype 받아쓰기로 켜세요.',
          mbError, MB_OK, IDOK);
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    StopApp;
end;
