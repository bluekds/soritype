; Windows x64 and ARM64, built with Inno Setup 6.7.4. The update never ships ASR weights.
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
#ifdef Onlyx64
#define Allowed "x64os"
#define Suffix "-x64"
#else
#ifdef Onlyarm64
#define Allowed "arm64"
#define Suffix "-arm64"
#else
#define Allowed "x64os or arm64"
#define Suffix ""
#endif
#endif
ArchitecturesAllowed={#Allowed}
ArchitecturesInstallIn64BitMode={#Allowed}
OutputDir={#OutDir}
#ifdef Update
#ifdef NoReadyTest
OutputBaseFilename=TEST-ONLY-no-ready-{#AppVersion}
#else
OutputBaseFilename=soritype-update-{#AppVersion}{#Suffix}
#endif
#else
OutputBaseFilename=soritype-setup-{#AppVersion}{#Suffix}
#endif
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\soritype.exe
UninstallDisplayName={code:DisplayTitle}
WizardStyle=modern
Compression=lzma2/fast
SolidCompression=no
TimeStampsInUTC=yes
; Legacy uv junctions. Never recurse through a reparse point.
RedirectionGuard=no
CloseApplications=no
RestartApplications=no
SetupMutex=Local\soritype_install
; Do not inherit the Python uninstaller's unconditional Run and recursive deletes.
UninstallLogMode=overwrite
ShowLanguageDialog=no
LanguageDetectionMethod=uilanguage
UsePreviousLanguage=no
[Messages]
en.ConfirmUninstall=Remove %1, all models including custom models, settings and replacements?%nCopy any files you want to keep before continuing.
ko.ConfirmUninstall=%1 및 개인 모델을 포함한 음성 인식 모델, 설정과 바꾸기 사전을 삭제합니다.%n남길 파일은 먼저 다른 곳에 복사하세요. 계속할까요?
[CustomMessages]
en.StartAtLogin=Start soritype with Windows
ko.StartAtLogin=Windows 시작 시 자동 실행
en.DesktopLink=Create a desktop shortcut
ko.DesktopLink=바탕 화면 바로 가기 만들기
[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
#ifndef Update
[Tasks]
Name: "autostart"; Description: "{cm:StartAtLogin}"; Check: NewInstall
Name: "desktopicon"; Description: "{cm:DesktopLink}"; Flags: unchecked; Check: NewInstall
#endif
[Files]
Source: "{#Stage}\soritype.install"; DestDir: "{app}"; DestName: "legacy-ko"; Flags: onlyifdoesntexist; Check: UpgradeInstall
#include Stage + "\files.iss"
Source: "{#Stage}\soritype.install"; DestDir: "{app}"; Flags: ignoreversion
#ifndef Update
Source: "{#Stage}\replacements.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist; Check: NewInstall
Source: "{#Stage}\bootstrap.cmd"; DestDir: "{app}"; DestName: "setup.cmd"; Flags: onlyifdoesntexist; Check: NewInstall
#endif
#include Stage + "\external.iss"

[UninstallDelete]
Type: filesandordirs; Name: "{app}\translator"
Type: files; Name: "{app}\translations.txt"
Type: files; Name: "{app}\legacy-ko"
Type: files; Name: "{app}\settings.json"
Type: files; Name: "{app}\settings.json.tmp"
Type: files; Name: "{app}\replacements.txt"
Type: files; Name: "{app}\setup.log"
Type: files; Name: "{app}\setup.cmd"
Type: files; Name: "{app}\setup.ps1"
Type: files; Name: "{app}\run.cmd"
Type: files; Name: "{app}\run_dictate.cmd"
Type: files; Name: "{app}\_python.cmd"
Type: files; Name: "{app}\requirements.txt"
Type: files; Name: "{app}\README.md"
Type: files; Name: "{app}\LICENSE"
Type: files; Name: "{app}\THIRD_PARTY_NOTICES.md"
Type: files; Name: "{app}\dictate.py"
Type: files; Name: "{app}\asr_engine.py"
Type: files; Name: "{app}\vad.py"
Type: files; Name: "{app}\win_input.py"
Type: files; Name: "{app}\updater.py"
Type: files; Name: "{app}\textclean.py"
Type: files; Name: "{app}\transcribe.py"
Type: files; Name: "{app}\live.py"
Type: files; Name: "{app}\assets\icon.ico"
Type: files; Name: "{app}\assets\tray_idle.png"
Type: files; Name: "{app}\assets\tray_busy.png"
Type: files; Name: "{app}\assets\tray_rec.png"
Type: files; Name: "{app}\assets\preview.png"
Type: dirifempty; Name: "{app}\assets"
Type: dirifempty; Name: "{app}\models"
Type: dirifempty; Name: "{app}"

[Code]
const
  IOAttempts = 15;
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#AppGuid}}_is1';
  KoreanName = 'soritype 받아쓰기';
  EnglishName = 'SoriType';
var
  ReusingGPU, Installing, Broken, GpuPlaced, Probed, Supported: Boolean;
  StartError: Integer;
  Arguments: array[0..5] of String;
  RunArgs, IOFailure: String;
  LegacyKorean: Boolean;
  PreviousName: String;
  ShortcutFailed: Boolean;
  PostFailed, Existing, Relaunch, Extracted, Fetching, Cancelled, Stopped, Finished, Switched: Boolean;
  Chosen, Root, Work, OriginalRun, TestModels: String;
  RunMine, HadRun, ChangedRun, HasRust: Boolean;
  Links: array[0..5] of String;
  Owned, Changed: array[0..5] of Boolean;
  Old: array[0..5] of AnsiString;
  DevicePage: TInputOptionWizardPage;
  Progress: TOutputProgressWizardPage;
  LaunchBox: TNewCheckBox;

function Norm(S: String): String;
begin
  Result := '';
  S := RemoveQuotes(Trim(S));
  StringChangeEx(S, '/', '\', True);
  if (Length(S) >= 3) and ((Copy(S,2,2) = ':\') or (Copy(S,1,2) = '\\')) then
    Result := Lowercase(RemoveBackslashUnlessRoot(ExpandFileName(S)));
end;

function LocalText(Korean, English: String): String;
begin
  if ActiveLanguage = 'ko' then Result := Korean else Result := English;
end;

function DisplayTitle(Param: String): String;
begin
  Result := LocalText(KoreanName, EnglishName);
  if (PreviousName=KoreanName) or (PreviousName=EnglishName) then Result := PreviousName;
end;

function UpgradeInstall: Boolean;
begin Result := Existing and LegacyKorean; end;

function BeforeLanguageSelection(V: String): Boolean;
var Sep, Major, Minor, I, Dots: Integer;
begin
  Result := True;
  Dots := 0;
  for I := 1 to Length(V) do begin
    if V[I] = '.' then begin
      if (I = 1) or (I = Length(V)) then exit;
      if V[I-1] = '.' then exit;
      Dots := Dots + 1;
    end else if (V[I] < '0') or (V[I] > '9') then exit;
  end;
  if (Dots < 1) or (Dots > 3) then exit;
  Sep := Pos('.', V);
  if Sep < 2 then exit;
  Major := StrToIntDef(Copy(V, 1, Sep-1), -1);
  Delete(V, 1, Sep);
  Sep := Pos('.', V + '.');
  Minor := StrToIntDef(Copy(V, 1, Sep-1), -1);
  Result := (Major < 0) or (Minor < 0) or
            ((Major < 1) or ((Major = 1) and (Minor < 10)));
end;

function NewInstall: Boolean;
begin Result := not Existing; end;
function Installint8: Boolean;
begin Result := NewInstall and (Chosen = 'cpu'); end;
function Installgpu_int8: Boolean;
begin Result := NewInstall and (Chosen = 'cuda'); end;


function Helper(const Script, Action: String): Boolean;
var Rc: Integer; Shell, Args: String;
begin
  Shell := ExpandConstant('{sysnative}\WindowsPowerShell\v1.0\powershell.exe');
  Args := '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "'+Script+'" -InstallRoot "'+Root+'" -Action '+Action;
  { Never pass the capture pipe on to a long-lived application. }
  if Pos('Launch',Action)=1 then
    Result := Exec(Shell,Args,ExpandConstant('{tmp}'),SW_HIDE,ewWaitUntilTerminated,Rc) and (Rc=0)
  else
    Result := ExecAndLogOutput(Shell,Args,ExpandConstant('{tmp}'),SW_HIDE,ewWaitUntilTerminated,Rc,nil) and (Rc=0);
end;


function Owner(Index: Integer; var Args: String): Boolean;
var Lines: TArrayOfString; Folder: String;
begin
  Folder := Work;
  if not IsUninstaller then Folder := Work+'\runtime';
  Result := LoadStringsFromFile(Folder+'\owner'+IntToStr(Index),Lines) and
            (GetArrayLength(Lines)=1) and (Copy(Lines[0],1,1)='!');
  if Result then Args := Copy(Lines[0],2,Length(Lines[0]));
end;

procedure Snapshot;
var I, Marker: Integer; Dir: array[0..2] of String;
begin
  Dir[0] := Root;
  Dir[1] := ExpandConstant('{userprograms}');
  Dir[2] := ExpandConstant('{userdesktop}');
  for I := 0 to 5 do begin
    Marker := I;
    if I < 3 then Links[I] := Dir[I]+'\'+KoreanName+'.lnk'
    else begin
      Marker := I+1; { owner3 belongs to Run }
      Links[I] := Dir[I-3]+'\'+EnglishName+'.lnk';
    end;
    Changed[I] := False;
    Owned[I] := FileExists(Links[I]) and Owner(Marker, Arguments[I]);
    if Owned[I] and not LoadStringFromFile(Links[I],Old[I]) then RaiseException(LocalText('바로 가기 백업 실패', 'Cannot back up shortcut'));
  end;
  HadRun := RegValueExists(HKCU,RunKey,'soritype');
  RunMine := HadRun and RegQueryStringValue(HKCU,RunKey,'soritype',OriginalRun) and Owner(3,RunArgs);
end;

type
  { Vtable order from Inno Setup CodeAutomation2. Only the setters below are used. }
  IShellLinkW = interface(IUnknown)
    '{000214F9-0000-0000-C000-000000000046}'
    procedure GetPath;
    procedure GetIDList;
    procedure SetIDList;
    procedure GetDescription;
    procedure SetDescription;
    function GetWorkingDirectory(Buffer: String; Capacity: Integer): HResult;
    function SetWorkingDirectory(Path: String): HResult;
    procedure GetArguments;
    function SetArguments(Value: String): HResult;
    procedure GetHotkey;
    procedure SetHotkey;
    procedure GetShowCmd;
    procedure SetShowCmd;
    procedure GetIconLocation;
    function SetIconLocation(Path: String; Index: Integer): HResult;
    procedure SetRelativePath;
    procedure Resolve;
    function SetPath(Path: String): HResult;
  end;
  IPersistFile = interface(IUnknown)
    '{0000010B-0000-0000-C000-000000000046}'
    procedure GetClassID;
    procedure IsDirty;
    function Load(Path: String; Mode: Longint): HResult;
    function Save(Path: String; Remember: BOOL): HResult;
  end;

procedure UpdateShortcut(Path, Exe, Args: String);
var Obj: IUnknown; Link: IShellLinkW; Persist: IPersistFile; Dir: String;
begin
  Obj := CreateComObject(StringToGuid('{00021401-0000-0000-C000-000000000046}'));
  Link := IShellLinkW(Obj);
  Persist := IPersistFile(Obj);
  OleCheck(Persist.Load(Path, 0));
  { SetPath may silently change the working directory. }
  SetLength(Dir, 32768);
  OleCheck(Link.GetWorkingDirectory(Dir, Length(Dir)));
  if Pos(#0, Dir)>0 then SetLength(Dir, Pos(#0, Dir)-1);
  OleCheck(Link.SetPath(Exe));
  OleCheck(Link.SetWorkingDirectory(Dir));
  OleCheck(Link.SetArguments(Args));
  OleCheck(Link.SetIconLocation(Exe, 0));
  OleCheck(Persist.Save(Path, True));
end;

function RepairShortcuts: Boolean;
var I: Integer;
begin
  Result := Existing;
  for I := 0 to 5 do if Owned[I] then Result := False;
end;

procedure ApplyShortcuts(Desktop: Boolean);
var I: Integer; Repair: Boolean; Exe, Description: String;
begin
  Repair := RepairShortcuts;
  Exe := Root+'\soritype.exe';
  Description := LocalText('soritype 받아쓰기: 단축키를 누른 채 말하고 떼기', 'SoriType: Hold the shortcut to speak, then release');
  for I := 0 to 5 do begin
    if Owned[I] then begin
      Changed[I] := True;
      UpdateShortcut(Links[I], Exe, Arguments[I]);
    end else if (NewInstall or Repair) and not Owned[(I+3) mod 6] and
        ((I<3) = (ActiveLanguage='ko')) and ((I mod 3<2) or (NewInstall and Desktop)) then begin
      if FileExists(Links[I]) then begin
        Log('Shortcut already exists: '+Links[I]);
        continue;
      end;
      try
        Changed[I] := True;
        CreateShellLink(Links[I], Description, Exe, '', Root, Exe, 0, SW_SHOWNORMAL);
      except
        ShortcutFailed := True;
        Log('Cannot create shortcut '+Links[I]+': '+GetExceptionMessage);
      end;
    end;
  end;
end;

procedure SwitchLinks;
var Wanted: Boolean;
begin
  Switched := True;
#ifdef Update
  ApplyShortcuts(False);
#else
  ApplyShortcuts(WizardIsTaskSelected('desktopicon'));
#endif
  Wanted := RunMine;
#ifndef Update
  if NewInstall and not HadRun then Wanted := WizardIsTaskSelected('autostart');
#endif
  if Wanted then begin
    ChangedRun := True;
    if RunArgs<>'' then RunArgs := ' '+RunArgs;
    if not RegWriteStringValue(HKCU,RunKey,'soritype','"'+Root+'\soritype.exe"'+RunArgs) then RaiseException(LocalText('자동 실행 등록 실패', 'Cannot register startup entry'));
  end;
end;


function NativeCreateDir(Path: String; Security: Integer): Boolean;
  external 'CreateDirectoryW@kernel32.dll stdcall';
function NativeRemoveDir(Path: String): Boolean;
  external 'RemoveDirectoryW@kernel32.dll stdcall';
function NativeMove(Source, Dest: String): Boolean;
  external 'MoveFileW@kernel32.dll stdcall';
function NativeDelete(Path: String): Boolean;
  external 'DeleteFileW@kernel32.dll stdcall';
function NativeCopy(Source, Dest: String; FailIfExists: Boolean): Boolean;
  external 'CopyFileW@kernel32.dll stdcall';

{ 100..1000 ms, capped at 9.5 seconds of sleep per operation. }
function RetryIO(Op, Source, Dest: String): Boolean;
var Attempt, Delay, Code: Integer;
begin
  Delay := 100;
  for Attempt := 1 to IOAttempts do begin
    if Op='move' then Result := NativeMove(Source,Dest)
    else if Op='copy' then Result := NativeCopy(Source,Dest,False)
    else if Op='delete' then Result := NativeDelete(Source)
    else if Op='mkdir' then begin
      Result := ForceDirectories(Source);
      if not Result then Result := NativeCreateDir(Source,0);
    end else begin
      Result := DelTree(Source,True,True,True);
      if not Result then Result := NativeRemoveDir(Source);
    end;
    if Result then exit;
    Code := DLLGetLastError;
    if ((Op='delete') or (Op='tree')) and ((Code=2) or (Code=3)) then begin Result := True; exit; end;
    IOFailure := 'Win32 '+IntToStr(Code)+' '+SysErrorMessage(Code);
    Log(Op+' '+Source+' -> '+Dest+' attempt '+IntToStr(Attempt)+': '+IOFailure);
    if Attempt<IOAttempts then Sleep(Delay);
    if Delay<1000 then Delay := Delay+100;
  end;
end;
function RetryDelete(Path: String): Boolean;
begin
  Result := RetryIO('delete',Path,'');
end;
function RetryCopy(Source, Dest: String): Boolean;
begin
  Result := RetryIO('copy',Source,Dest);
end;

procedure RestoreError(const Name: String);
begin
  Broken := True;
  Log(LocalText('복구 실패: ', 'Restore failed: ')+Name);
end;
procedure SaveOrRestore(const Name: String; Save: Boolean);
var FromPath, ToPath: String;
begin
  FromPath := Root+'\'+Name;
  ToPath := Work+'\old\'+Name;
  if Save then begin
    if FileExists(ToPath) and not RetryDelete(ToPath) then RaiseException(LocalText('백업 초기화 실패: ', 'Cannot clear backup: ')+IOFailure);
    if FileExists(FromPath) and (not RetryIO('mkdir',ExtractFileDir(ToPath),'') or
       not RetryCopy(FromPath,ToPath)) then RaiseException(LocalText('이전 파일 보관 실패: ', 'Cannot back up previous file: ')+Name+': '+IOFailure);
  end else if FileExists(ToPath) then begin
    if (not RetryIO('mkdir',ExtractFileDir(FromPath),'') or not RetryCopy(ToPath,FromPath)) then
      if not FileExists(FromPath) or (GetSHA256OfFile(FromPath)<>GetSHA256OfFile(ToPath)) then RestoreError(Name);
  end else if FileExists(FromPath) and not RetryDelete(FromPath) then RestoreError(Name);
end;
#include Stage + "\backup.iss"

function GPUAction(Action: String): Boolean;
begin
  Result := Helper(Work+'\runtime\setup.ps1',Action+' -Version {#AppVersion}');
end;
procedure Commit;
begin
  Finished := True;
  if GpuPlaced and not GPUAction('Commit') then begin
    Sleep(500);
    if not GPUAction('Commit') then Log(LocalText('GPU 백업 정리를 다음 게시 때 재시도합니다.', 'GPU backup cleanup will be retried.'));
  end;
end;

procedure Restore(StartOld: Boolean);
var I, Rc, Sep: Integer; Target, Params: String;
begin
  if Finished then exit;
  Finished := True;
  if Switched then begin
    for I := 0 to 5 do
      if Changed[I] then begin
        if Owned[I] then begin
          if not SaveStringToFile(Links[I],Old[I],False) then RestoreError(Links[I]);
        end else if FileExists(Links[I]) and not RetryDelete(Links[I]) then RestoreError(Links[I]);
      end;
    if ChangedRun then begin
      if HadRun then begin
        if not RegWriteStringValue(HKCU,RunKey,'soritype',OriginalRun) then RestoreError('Run');
      end else if RegValueExists(HKCU,RunKey,'soritype') and not RegDeleteValue(HKCU,RunKey,'soritype') then RestoreError('Run');
    end;
  end;
  if GpuPlaced and not GPUAction('Undo') then RestoreError('GPU');
  if Installing and Existing then BackupRust(False);
  if Broken then begin
    SuppressibleMsgBox(LocalText('일부 파일을 복구하지 못했습니다. 앱을 실행하지 말고 복구 설치하세요.', 'Some files could not be restored. Repair the installation before starting the app.'),mbError,MB_OK,IDOK);
    exit;
  end;
  if StartOld and Existing and Stopped and not CheckForMutexes('Local\voice_asr_dictate') then begin
    Target := '';
    for I := 5 downto 0 do if Owned[I] then Target := Links[I];
    Params := '';
    if (Target = '') and RunMine then begin
      Target := Trim(OriginalRun);
      if Copy(Target,1,1)='"' then begin
        Delete(Target,1,1);
        Sep := Pos('"',Target);
      end else Sep := Pos(' ',Target);
      if Sep>0 then begin
        Params := Trim(Copy(Target,Sep+1,Length(Target)));
        Target := Copy(Target,1,Sep-1);
      end;
    end;
    if (Target = '') and HasRust then Target := Root+'\soritype.exe';
    if (Target = '') and not HasRust then Target := Root+'\run_dictate.cmd';
    if (Target <> '') and FileExists(Target) then
      ShellExec('',Target,Params,Root,SW_SHOWNORMAL,ewNoWait,Rc);
  end;
end;

function DirIsEmpty(const Path: String): Boolean; forward;
function InitializeSetup(): Boolean;
var Requested, PreviousVersion: String;
begin
  Relaunch := ExpandConstant('{param:relaunch|0}')='1';
  Existing := RegQueryStringValue(HKCU,UninstallKey,'InstallLocation',Root);
  LegacyKorean := Existing;
  if Existing and RegQueryStringValue(HKCU,UninstallKey,'DisplayVersion',PreviousVersion) then
    LegacyKorean := BeforeLanguageSelection(PreviousVersion);
  Root := RemoveBackslashUnlessRoot(Root);
  Requested := ExpandConstant('{param:dir|}');
  Result := not Existing or ((Norm(Root)<>'') and ((Requested='') or (Norm(Requested)=Norm(Root))));
  if Result and Existing and not FileExists(Root+'\dictate.py') and not FileExists(Root+'\soritype.install') then begin
    Result := not DirExists(Root) or DirIsEmpty(Root);
    Existing := False;
  end;
  if Existing then RegQueryStringValue(HKCU,UninstallKey,'DisplayName',PreviousName);
#ifdef Update
  Result := Result and Existing;
#endif
  if not Result then SuppressibleMsgBox(LocalText('기존 soritype 설치 위치를 확인하세요. 신규 설치는 전체 설치 파일을 사용하세요.', 'Check the installation path. For a new installation, use the full installer.'),mbError,MB_OK,IDOK);
end;

procedure StopTransfer;
begin
  if Fetching and not Cancelled then begin
    Cancelled := True;
    SaveStringToFile(Work+'\cancel','stop',False);
    WizardForm.CancelButton.Enabled := False;
  end;
end;

procedure InitializeWizard;
begin
  if Existing then WizardForm.DirEdit.Text := Root;
  DevicePage := CreateInputOptionPage(wpSelectDir,LocalText('음성 인식 장치', 'Speech recognition device'),LocalText('이 PC에서 사용할 모델 하나만 받습니다.', 'Download one model for this PC.'),
    LocalText('인터넷 연결이 필요합니다.', 'Internet access required.'),True,False);
  if not IsArm64 then DevicePage.SubCaptionLabel.Caption := LocalText('인터넷 연결이 필요합니다. 설치한 뒤 설정에서 장치를 바꿀 수 있습니다.', 'Internet access required. You can change devices later in Settings.');
  DevicePage.Add(LocalText('CPU (약 560 MB)', 'CPU (about 560 MB)'));
  if not IsArm64 then DevicePage.Add(LocalText('NVIDIA GPU (CUDA 13, 모델과 라이브러리 최대 1,448 MB)', 'NVIDIA GPU (CUDA 13, up to 1,448 MB with libraries)'));
  DevicePage.SelectedValueIndex := 0;
  Progress := CreateOutputProgressPage(LocalText('soritype 준비', 'Preparing soritype'),LocalText('모델과 실행 파일을 확인합니다.', 'Checking model and app files.'));
  LaunchBox := TNewCheckBox.Create(WizardForm);
  LaunchBox.Parent := WizardForm.FinishedPage;
  LaunchBox.Left := WizardForm.FinishedLabel.Left;
  LaunchBox.Top := WizardForm.FinishedLabel.Top+ScaleY(100);
  LaunchBox.Width := ScaleX(270);
  LaunchBox.Caption := LocalText('지금 실행하고 설정 열기', 'Run now and open settings');
  LaunchBox.Checked := True;
  LaunchBox.Visible := not Relaunch;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin Result := Existing and ((PageID=DevicePage.ID) or (PageID=wpSelectDir) or (PageID=wpSelectTasks)); end;

procedure CancelButtonClick(CurPageID: Integer; var Cancel, Confirm: Boolean);
begin
  if Fetching then begin
    Cancel := False;
    Confirm := False;
    StopTransfer;
  end;
end;

function Field(Line, Key: String): String;
var Idx: Integer;
begin
  Key := '"'+Key+'":';
  Idx := Pos(Key,Line);
  Result := '';
  if Idx=0 then exit;
  Delete(Line,1,Idx+Length(Key)-1);
  if Copy(Line,1,1)='"' then Delete(Line,1,1);
  while (Length(Line)>0) and (Pos(Copy(Line,1,1),'",}')=0) do begin
    Result := Result+Copy(Line,1,1);
    Delete(Line,1,1);
  end;
end;


function GetVolumePathName(const Name: String; Volume: String; Len: DWORD): Boolean;
  external 'GetVolumePathNameW@kernel32.dll stdcall';
function VolumeOf(Path: String): String;
var Buf: String;
begin
  while not DirExists(Path) do begin
    if ExtractFileDir(Path)=Path then RaiseException(LocalText('설치 드라이브를 확인하세요.', 'Check the installation drive.'));
    Path := ExtractFileDir(Path);
  end;
  SetLength(Buf,1024);
  if not GetVolumePathName(Path,Buf,1024) then RaiseException(LocalText('볼륨 조회 실패', 'Cannot query volume'));
  if Pos(#0,Buf)>0 then SetLength(Buf,Pos(#0,Buf)-1);
  if Buf='' then RaiseException(LocalText('볼륨 경로 조회 실패', 'Cannot find volume path'));
  Result := Lowercase(Buf);
end;
procedure RequireMiB(Path: String; Need: Integer);
var Free, Total: Int64;
begin
  if not GetSpaceOnDisk64(Path,Free,Total) then RaiseException(LocalText('남은 디스크 공간을 확인할 수 없습니다.', 'Cannot check free disk space.'));
  if Free div 1048576 < Need then RaiseException(Path+LocalText(' 드라이브에 ', ' requires ')+IntToStr(Need)+LocalText(' MiB 이상이 필요합니다. 현재 ', ' MiB. Available: ')+IntToStr(Free div 1048576)+LocalText(' MiB 남았습니다.', ' MiB.'));
end;
procedure CheckSpace(BeforeFetch: Boolean);
var Tmp, App: String; T, A: Integer;
begin
  Tmp := VolumeOf(ExpandConstant('{tmp}'));
  App := VolumeOf(Root);
  T := 96;
  A := 96;
  { Retain the old installation. Free space excludes the files already on disk.
    T covers extraction plus backups, A covers final files and rollback overhead. }
  if NewInstall then begin
    A := A+640;
    if BeforeFetch then T := T+1280;
  end;
  if (Chosen='cuda') and not ReusingGPU then begin
    A := A+1408;
    if BeforeFetch then T := T+2432;
  end;
  if App=Tmp then RequireMiB(App,T+A)
  else begin RequireMiB(Tmp,T); RequireMiB(App,A); end;
end;

procedure ProbeLine(const S: String; const Error, FirstLine: Boolean);
var Sm: Integer;
begin
  if Error then exit;
  Sm := StrToIntDef(Field(S,'sm'),0);
  Supported := (StrToIntDef(Field(S,'version'),0)>={#DriverMin}) and (Sm>={#SmMin}) and (Sm<={#SmMax});
end;
procedure ExtractNative(Name, Subdir: String);
var Src, Dir, Dest: String;
begin
  if IsArm64 then Src := 'arm64-'+Name else Src := 'x64-'+Name;
  ExtractTemporaryFile(Src);
  Dir := ExpandConstant('{tmp}\')+'{app}'+Subdir;
  Dest := Dir+'\'+Name;
  if not RetryIO('mkdir',Dir,'') or not RetryDelete(Dest) or
     not RetryIO('move',ExpandConstant('{tmp}\')+Src,Dest) then
    RaiseException(LocalText('파일 준비 실패 ', 'Cannot prepare file: ')+Name+': '+IOFailure);
end;

function PostFailureText: String;
begin
  if Broken then Result := LocalText('일부 파일을 복구하지 못했습니다. 앱을 실행하지 말고 복구 설치하세요.', 'Some files could not be restored. Repair the installation before starting the app.')
  else if Existing then Result := LocalText('업데이트를 마치지 못해 이전 실행 경로로 복귀했습니다. 앱을 닫고 다시 시도하세요.', 'Update failed. The previous version was restored. Close the app and retry.')
  else Result := LocalText('설치를 마치지 못했습니다. 실행 중인 앱을 닫고 설치 프로그램을 다시 실행하세요.', 'Setup failed. Close running apps and run setup again.');
end;

procedure CurPageChanged(PageID: Integer);
var Rc: Integer;
begin
  if (PageID=wpFinished) and PostFailed then begin
    LaunchBox.Visible := False;
    WizardForm.FinishedHeadingLabel.Caption := LocalText('설치를 마치지 못했습니다', 'Installation incomplete');
    WizardForm.FinishedLabel.Caption := PostFailureText;
  end;
  if (PageID=DevicePage.ID) and NewInstall and not IsArm64 and not Probed then begin
    Supported := False;
    DevicePage.CheckListBox.ItemEnabled[1] := False;
    try
      ExtractNative('soritype.exe','');
      Probed := True;
      if not ExecAndLogOutput(ExpandConstant('{tmp}\')+'{app}\soritype.exe','--gpu-probe',ExpandConstant('{tmp}'),SW_HIDE,ewWaitUntilTerminated,Rc,@ProbeLine) or (Rc<>0) then Supported := False;
    except
      Supported := False;
      Log(GetExceptionMessage);
    end;
    DevicePage.CheckListBox.ItemEnabled[1] := Supported;
    if not Supported then DevicePage.SubCaptionLabel.Caption := LocalText('지원하는 NVIDIA 장치 또는 드라이버가 없어 CPU를 사용합니다.', 'No supported NVIDIA GPU or driver found. Using CPU.');
  end;
end;

function EnableWindow(hWnd: HWND; Enable: Boolean): Boolean;
  external 'EnableWindow@user32.dll stdcall';

function GetSystemMenu(hWnd: HWND; Revert: Boolean): THandle;
  external 'GetSystemMenu@user32.dll stdcall';
function EnableMenuItem(Menu: THandle; Item, Flags: Cardinal): Integer;
  external 'EnableMenuItem@user32.dll stdcall';

procedure OnOutput(const S: String; const Error, FirstLine: Boolean);
var N, Total: Integer;
begin
  if WizardSilent or Error or (Field(S,'event')<>'progress') then exit;
  { ExecAndLogOutput disables the wizard while waiting for the child. }
  if Fetching then EnableWindow(WizardForm.Handle,True);
  N := StrToIntDef(Field(S,'received'),0);
  Total := StrToIntDef(Field(S,'total'),0);
  Progress.SetText(Field(S,'id')+'   '+IntToStr(N div 1000000)+' / '+IntToStr(Total div 1000000)+' MB',
    LocalText('누적 ', 'Total: ')+IntToStr(StrToInt64Def(Field(S,'aggregate_received'),0) div 1000000)+LocalText(' MB · 시도 ', ' MB · Attempt ')+Field(S,'attempt'));
  Progress.SetProgress(N div 1024,Total div 1024);
end;

{ Results 15 and 16 mean that Windows did not start the staged app at all.
  15 is a policy refusal, such as Smart App Control. Keep the list in step
  with Get-SoriStartFailure in paths.ps1. }
function StartFailure(Error: Integer): Integer;
begin
  StartError := Error;
  Log('Cannot start soritype.exe: '+IntToStr(Error)+' '+SysErrorMessage(Error));
  if (Error=1260) or ((Error>=4550) and (Error<=4559)) or ((Error>=4580) and (Error<=4583)) then Result := 15
  else Result := 16;
end;

function Fetch(Mode: String): Integer;
var Args, Models, OldCaption: String; Rc, OldWidth, OldLeft: Integer;
begin
  ReusingGPU := Mode='reuse';
  CheckSpace(True);
  RetryDelete(Work+'\self-test.sha256');
  RetryDelete(Work+'\cancel');
  Fetching := True;
  Cancelled := False;
  Models := Work+'\models';
  if Existing then Models := TestModels;
  Args := '--fetch --installer-proof --models "'+Models+'" --runtime "'+Work+'\runtime" --device '+Chosen+' --cancel-file "'+Work+'\cancel"';
  if Mode<>'' then Args := Args+' --runtime-only '+Mode;
  if not WizardSilent then begin
    OldCaption := WizardForm.CancelButton.Caption;
    OldWidth := WizardForm.CancelButton.Width;
    OldLeft := WizardForm.CancelButton.Left;
  end;
  try
    if not WizardSilent then begin
      Progress.Show;
      { psNoButtons hides Cancel and disables SC_CLOSE. Inno routes Close
        through CancelButtonClick only when Cancel can take focus. }
      WizardForm.CancelButton.Caption := LocalText('다운로드 취소', 'Cancel download');
      WizardForm.CancelButton.Left := OldLeft+OldWidth-ScaleX(130);
      WizardForm.CancelButton.Width := ScaleX(130);
      WizardForm.CancelButton.Enabled := True;
      WizardForm.CancelButton.Visible := True;
      EnableMenuItem(GetSystemMenu(WizardForm.Handle,False),$F060,0);
    end;
    if not ExecAndLogOutput(Work+'\soritype.exe',Args,Work,SW_HIDE,ewWaitUntilTerminated,Rc,@OnOutput) then Rc := StartFailure(Rc);
    if Cancelled then Rc := 7;
    Result := Rc;
  finally
    if not WizardSilent then begin
      WizardForm.CancelButton.Caption := OldCaption;
      WizardForm.CancelButton.Left := OldLeft;
      WizardForm.CancelButton.Width := OldWidth;
      Progress.Hide;
    end;
    Fetching := False;
  end;
end;

function Failure(Code: Integer): String;
var Detail: String;
begin
  case Code of
    0: Result := '';
    2: Result := LocalText('설치 인자 또는 Silero 파일을 확인하세요.', 'Check setup arguments or the Silero file.');
    3: Result := LocalText('DLL 또는 실행 장치를 초기화하지 못했습니다.', 'Cannot initialize DLL or device.');
    4: Result := LocalText('기존 모델을 읽을 수 없습니다.', 'Cannot read existing model.');
    5: Result := LocalText('모델 추론 시험에 실패했습니다.', 'Model inference test failed.');
    14: Result := LocalText('음성 인식 자체 시험 결과가 틀렸습니다. 모델과 장치 호환성을 확인하세요.', 'Recognition test failed. Check model and device compatibility.');
    6: Result := LocalText('다운로드에 실패했습니다. 연결을 확인하세요.', 'Download failed. Check your connection.');
    7: Result := LocalText('다운로드를 취소했습니다.', 'Download canceled.');
    8: Result := LocalText('장치 또는 모델 자체 시험에 실패했습니다. GPU 드라이버와 지원 범위를 확인하세요.', 'Device or model test failed. Check GPU support and drivers.');
    9: Result := LocalText('디스크 공간이 부족합니다.', 'Not enough disk space.');
    10: Result := LocalText('설치 경로에 쓸 수 없습니다.', 'Cannot write to installation path.');
    11: Result := LocalText('SHA-256이 일치하지 않습니다.', 'SHA-256 mismatch.');
    12: Result := LocalText('패키지 구조가 올바르지 않습니다.', 'Invalid package structure.');
    13: Result := LocalText('새 GPU 라이브러리가 필요합니다. 수동으로 업데이트하세요.', 'New GPU libraries required. Update manually.');
    15: begin
      Result := LocalText('Windows가 soritype.exe 실행을 막았습니다. 서명하지 않은 앱이라 ''스마트 앱 컨트롤''이 켜진 PC에서는 막힐 수 있습니다.',
        'Windows blocked soritype.exe. The app is not signed, so Smart App Control may block it.')+#13#10#13#10;
      if Existing then Result := Result+LocalText('이전 버전은 그대로 남아 있습니다.', 'Your previous version is unchanged.')
      else Result := Result+LocalText('설치하지 않고 쓰는 portable 판을 써 보세요.', 'Try the portable version, which needs no installation.');
      Result := Result+#13#10+LocalText('안내: ', 'Help: ')+'github.com/bluekds/soritype';
    end;
    16: begin
      Result := LocalText('soritype.exe를 실행하지 못했습니다.', 'Cannot start soritype.exe.');
      if StartError<>0 then begin
        Detail := SysErrorMessage(StartError);
        StringChangeEx(Detail,'%1','soritype.exe',True);
        Result := Result+#13#10+Detail;
      end;
    end;
    else Result := LocalText('설치 준비 오류 ', 'Setup error ')+IntToStr(Code);
  end;
end;

function DirIsEmpty(const Path: String): Boolean;
var F: TFindRec;
begin
  Result := True;
  if FindFirst(Path+'\*',F) then try
    repeat
      if (F.Name<>'.') and (F.Name<>'..') then begin Result := False; exit; end;
    until not FindNext(F);
  finally FindClose(F); end;
end;

{ A migrated installation may have no public standard pack. Prefer a CPU test. }
function ExistingModels: String;
var F: TFindRec; Candidate: String;
begin
  Result := Root+'\models';
  if FileExists(Result+'\int8\encoder.onnx') then exit;
  if FindFirst(Root+'\models\custom\m*',F) then try
    repeat
      Candidate := Root+'\models\custom\'+F.Name;
      if ((F.Attributes and $400)=0) and FileExists(Candidate+'\model.json') then begin
        if FileExists(Candidate+'\int8\encoder.onnx') then begin Result := Candidate; exit; end;
        if not IsArm64 and HasRust and FileExists(Candidate+'\gpu_int8\encoder.onnx') then Result := Candidate;
      end;
    until not FindNext(F);
  finally FindClose(F); end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var Rc: Integer; Temp: String;
begin
  Result := LocalText('설치를 준비하지 못했습니다.', 'Cannot prepare installation.');
  Finished := False;
  StartError := 0;
  try
    if Existing and (Norm(ExpandConstant('{app}'))<>Norm(Root)) then begin
      Result := LocalText('등록된 설치 폴더가 다릅니다.', 'Registered installation folder differs.'); exit;
    end;
    Root := RemoveBackslashUnlessRoot(ExpandConstant('{app}'));
    if NewInstall and DirExists(Root) and not DirIsEmpty(Root) then begin
      Result := LocalText('처음 설치할 때는 비어 있는 새 폴더를 선택하세요.', 'Choose an empty folder for a new installation.'); exit;
    end;
    if not Extracted then begin
      Work := ExpandConstant('{tmp}\payload');
      if not FileExists(ExpandConstant('{tmp}\')+'{app}\soritype.exe') then ExtractNative('soritype.exe','');
      ExtractTemporaryFiles('{app}\runtime\setup.cmd');
      ExtractNative('manifest.json','\runtime');
      ExtractTemporaryFiles('{app}\runtime\setup.ps1');
      ExtractTemporaryFiles('{app}\runtime\paths.ps1');
      ExtractNative('msvcp140.dll','\runtime');
      ExtractNative('msvcp140_1.dll','\runtime');
      ExtractNative('vcruntime140.dll','\runtime');
      if not IsArm64 then ExtractNative('vcruntime140_1.dll','\runtime');
      ExtractNative('libportaudio64bit.dll','\runtime');
      ExtractNative('onnxruntime.dll','\runtime');
      ExtractNative('onnxruntime_providers_shared.dll','\runtime');
      ExtractTemporaryFiles('{app}\models\silero_vad.onnx');
      Temp := ExpandConstant('{tmp}\')+'{app}';
      if DirExists(Work) and not RetryIO('tree',Work,'') then RaiseException(LocalText('이전 임시 폴더 정리 실패: ', 'Cannot clear old temporary folder: ')+IOFailure);
      if not RetryIO('move',Temp,Work) then RaiseException(LocalText('임시 폴더 준비 실패: ', 'Cannot prepare temporary folder: ')+IOFailure);
      Extracted := True;
    end;
    Stopped := False;
    Switched := False;
    ChangedRun := False;
    RunArgs := '';
    Chosen := 'cpu';
    CheckSpace(False);
    HasRust := Existing and FileExists(Root+'\soritype.install');
    if Existing then Stopped := True;
    if not Helper(Work+'\runtime\setup.ps1','Stop') then RaiseException(LocalText('기존 앱 종료 실패', 'Cannot close the app'));
    Snapshot;
    if CheckForMutexes('Local\voice_asr_dictate') then RaiseException(LocalText('다른 soritype 앱을 먼저 종료하세요.', 'Close other copies of soritype first.'));
    Chosen := 'cpu';
    if Existing then begin
      BackupRust(True);
      TestModels := ExistingModels;
      { Action Test chooses light or tiny when the root has no standard pack.
        Without any compatible model, startup offers recovery. }
      if not IsArm64 and HasRust and not FileExists(TestModels+'\int8\encoder.onnx') and FileExists(TestModels+'\gpu_int8\encoder.onnx') then begin
        Chosen := 'cuda';
        Rc := Fetch('reuse');
        if (Rc=13) and not WizardSilent then
          if MsgBox(LocalText('GPU 라이브러리를 최대 952 MB 받습니다. 계속할까요?', 'Download up to 952 MB of GPU libraries?'),mbConfirmation,MB_YESNO or MB_DEFBUTTON2)=IDYES then Rc := Fetch('download');
      end else begin
        RetryDelete(Work+'\self-test.sha256');
        if not Exec(ExpandConstant('{sysnative}\WindowsPowerShell\v1.0\powershell.exe'),
          '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "'+Work+'\runtime\setup.ps1" -InstallRoot "'+Root+'" -Action Test -Models "'+TestModels+'"',Work,SW_HIDE,ewWaitUntilTerminated,Rc) then Rc := 3;
        { self-test code 6 is distinct from fetch network error 6. }
        if Rc=6 then Rc := 14;
      end;
    end else begin
      if not IsArm64 and (DevicePage.SelectedValueIndex=1) then Chosen := 'cuda';
      Rc := Fetch('');
      { The CPU model needs the same soritype.exe. Do not offer it when that cannot start. }
      if (Chosen='cuda') and (Rc<>0) and (Rc<>7) and (Rc<>15) and (Rc<>16) and not WizardSilent then
        if MsgBox(Failure(Rc)+#13#10+LocalText('대신 CPU 모델을 약 560 MB 받을까요?', 'Download the CPU model instead (about 560 MB)?'),mbConfirmation,MB_YESNO or MB_DEFBUTTON2)=IDYES then begin
          Chosen := 'cpu';
          Rc := Fetch('');
        end;
    end;
    Result := Failure(Rc);
    if Result='' then CheckSpace(False);
    if (Result='') and CheckForMutexes('Local\voice_asr_dictate') then Result := LocalText('다른 앱이 실행되었습니다. 종료한 뒤 다시 시도하세요.', 'Another instance started. Close it and try again.');
  except
    Result := GetExceptionMessage;
  end;
  if (Result<>'') and Stopped then Restore(Relaunch);
end;

procedure Launch(Show: Boolean);
var Action: String;
begin
  Action := 'Launch';
  if Show then Action := Action+' -ShowSettings';
  if not Helper(Work+'\runtime\setup.ps1',Action) then begin
    if Existing then begin
      PostFailed := True;
      Restore(True);
      if not Broken then SuppressibleMsgBox(LocalText('120초 안에 준비되지 않아 이전 실행 경로로 복귀했습니다.', 'Startup timed out after 120 seconds. The previous version was restored.'),mbError,MB_OK,IDOK);
    end else begin
      Commit;
      SuppressibleMsgBox(LocalText('설치는 끝났지만 앱을 시작하지 못했습니다. 시작 메뉴에서 다시 실행하세요.', 'Installation complete, but the app did not start. Start it from the Start menu.'),mbError,MB_OK,IDOK);
    end;
  end else Commit;
end;
function GetCustomSetupExitCode: Integer;
begin
  Result := 0;
  if PostFailed then Result := 5;
end;
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep=ssInstall then Installing := True;
  if CurStep=ssPostInstall then begin
    try
      if Chosen='cuda' then begin
        if not GPUAction('Publish') then begin
          if FileExists(Work+'\gpu-new') then GpuPlaced := True;
          RaiseException(LocalText('GPU 런타임 교체 실패', 'Cannot replace GPU runtime'));
        end;
        GpuPlaced := True;
      end;
      if FileExists(Work+'\self-test.sha256') then begin
        if GpuPlaced then RetryCopy(Work+'\self-test.sha256',Root+'\runtime\{#AppVersion}\win-x64-gpu\self-test.sha256')
        else RetryCopy(Work+'\self-test.sha256',Root+'\runtime\self-test.sha256');
      end;
      SwitchLinks;
    except
      PostFailed := True;
      Log(GetExceptionMessage);
      Restore(Relaunch);
      if not Broken then SuppressibleMsgBox(PostFailureText,mbError,MB_OK,IDOK);
      exit;
    end;
    if ShortcutFailed and not WizardSilent then
      MsgBox(LocalText('바로 가기를 만들지 못했습니다. 설치 폴더의 soritype.exe 를 실행하세요.',
        'Could not create a shortcut. Run soritype.exe in the installation folder.'), mbInformation, MB_OK);
    if Relaunch then Launch(False);
  end;
  if (CurStep=ssDone) and not Finished then begin
    if not WizardSilent and LaunchBox.Checked then Launch(True)
    else Commit;
  end;
end;

procedure DeinitializeSetup;
begin
  if not Finished and (Stopped or Installing) then Restore(Relaunch);
end;

function InitializeUninstall(): Boolean;
var RegisteredRoot: String;
begin
  Root := RemoveBackslashUnlessRoot(ExpandConstant('{app}'));
  Result := RegQueryStringValue(HKCU,UninstallKey,'InstallLocation',RegisteredRoot) and
    (Norm(Root)=Norm(RegisteredRoot)) and (FileExists(Root+'\soritype.install') or FileExists(Root+'\dictate.py'));
  if not Result then SuppressibleMsgBox(LocalText('설치 위치나 실행 중인 앱을 확인할 수 없습니다.', 'Cannot verify installation path or running app.'),mbError,MB_OK,IDOK);
end;
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var I, Rc: Integer; FailureMessage: String;
begin
  if CurUninstallStep=usUninstall then begin
    Work := ExpandConstant('{tmp}');
    FailureMessage := LocalText('제거 도구 준비 실패', 'Cannot prepare uninstaller');
    try
      WriteSupport;
      if not Exec(ExpandConstant('{sysnative}\WindowsPowerShell\v1.0\powershell.exe'),
        '-NoProfile -NonInteractive -Command "$ErrorActionPreference=''Stop''; foreach($n in ''paths.ps1'',''setup.ps1''){[IO.File]::WriteAllBytes((Join-Path $pwd $n),[Convert]::FromBase64String([IO.File]::ReadAllText((Join-Path $pwd ($n+''.b64'')))))}"',
        Work,SW_HIDE,ewWaitUntilTerminated,Rc) or (Rc<>0) then RaiseException(FailureMessage);
      FailureMessage := LocalText('기존 앱 또는 데이터 폴더 정리 실패. 잠금을 해제한 뒤 다시 시도하세요.', 'Cannot remove previous app or data folder. Unlock files and retry.');
      if not SaveStringToFile(Work+'\uninstall-only','1',False) or not Helper(Work+'\setup.ps1','Remove') then RaiseException(FailureMessage);
      FailureMessage := LocalText('바로 가기를 확인할 수 없습니다. 잠금을 해제한 뒤 다시 시도하세요.', 'Cannot verify shortcuts. Unlock files and retry.');
      Snapshot;
    except
      Log(GetExceptionMessage);
      SuppressibleMsgBox(FailureMessage,mbError,MB_OK,IDOK);
      Abort;
    end;
    if RunMine then RegDeleteValue(HKCU,RunKey,'soritype');
    for I := 0 to 5 do if Owned[I] then RetryDelete(Links[I]);
  end;
end;
