; Windows x64, built with Inno Setup 6.7.4. The update never ships ASR weights.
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
UninstallDisplayIcon={app}\soritype.exe
UninstallDisplayName=soritype 받아쓰기
WizardStyle=modern
Compression=lzma2/fast
SolidCompression=no
; Legacy uv junctions. Never recurse through a reparse point.
RedirectionGuard=no
CloseApplications=no
RestartApplications=no
SetupMutex=Local\soritype_install
; Do not inherit the Python uninstaller's unconditional Run and recursive deletes.
UninstallLogMode=overwrite
[Languages]
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
#ifndef Update
[Tasks]
Name: "autostart"; Description: "Windows 시작 시 자동 실행"; Check: NewInstall
Name: "desktopicon"; Description: "바탕 화면 바로 가기 만들기"; Flags: unchecked; Check: NewInstall
#endif
[Files]
Source: "{#Stage}\payload\soritype.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\payload\runtime\*"; DestDir: "{app}\runtime"; Flags: ignoreversion recursesubdirs
Source: "{#Stage}\payload\models\*"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "{#Stage}\soritype.install"; DestDir: "{app}"; Flags: ignoreversion
#ifndef Update
Source: "..\replacements.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist; Check: NewInstall
Source: "bootstrap.cmd"; DestDir: "{app}"; DestName: "setup.cmd"; Flags: onlyifdoesntexist; Check: NewInstall
#endif
#include Stage + "\external.iss"

[UninstallDelete]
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
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#AppGuid}}_is1';
  LinkName = 'soritype 받아쓰기.lnk';
var
  Existing, Relaunch, Extracted, Fetching, Cancelled, Stopped, Finished, Switched: Boolean;
  Chosen, Root, Work, OriginalRun: String;
  RunMine, HadRun, ChangedRun, HasRust: Boolean;
  Links: array[0..2] of String;
  Owned, Changed: array[0..2] of Boolean;
  Old: array[0..2] of AnsiString;
  DevicePage: TInputOptionWizardPage;
  Progress: TOutputProgressWizardPage;
  LaunchBox: TNewCheckBox;
  StopButton: TNewButton;

function Norm(S: String): String;
begin
  Result := '';
  S := RemoveQuotes(Trim(S));
  StringChangeEx(S, '/', '\', True);
  if (Length(S) >= 3) and ((Copy(S,2,2) = ':\') or (Copy(S,1,2) = '\\')) then
    Result := Lowercase(RemoveBackslashUnlessRoot(ExpandFileName(S)));
end;

function NewInstall: Boolean;
begin Result := not Existing; end;
function Installint8: Boolean;
begin Result := NewInstall and (Chosen = 'cpu'); end;
function Installgpu_int8: Boolean;
begin Result := NewInstall and (Chosen = 'cuda'); end;
function InstallRuntime: Boolean;
begin Result := Chosen = 'cuda'; end;

function Helper(const Script, Action: String): Boolean;
var Rc: Integer;
begin
  Result := Exec(ExpandConstant('{sysnative}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "'+Script+'" -InstallRoot "'+Root+'" -Action '+Action,
    ExpandConstant('{tmp}'), SW_HIDE, ewWaitUntilTerminated, Rc) and (Rc = 0);
end;

function IsMine(Target, Args: String): Boolean;
begin
  Result := Norm(Target) = Norm(Root+'\soritype.exe');
  if Result then exit;
  Target := Lowercase(ExtractFileName(Target));
  if (Target <> 'pythonw.exe') and (Target <> 'python.exe') then exit;
  Args := Trim(Args);
  if Copy(Args,1,3) = '-s ' then Delete(Args,1,3);
  Result := Norm(Args) = Norm(Root+'\dictate.py');
end;

function OwnRun(Line: String): Boolean;
var K: Integer; Target: String;
begin
  Line := Trim(Line);
  if Copy(Line,1,1) = '"' then begin
    Delete(Line,1,1);
    K := Pos('"',Line);
    if K = 0 then begin Result := False; exit; end;
  end else begin
    K := Pos(' ',Line);
    if K = 0 then K := Length(Line)+1;
  end;
  Target := Copy(Line,1,K-1);
  Result := IsMine(Target,Copy(Line,K+1,Length(Line)));
end;

procedure Snapshot;
var I: Integer; Shell, Link: Variant;
begin
  Links[0] := Root+'\'+LinkName;
  Links[1] := ExpandConstant('{userprograms}\')+LinkName;
  Links[2] := ExpandConstant('{userdesktop}\')+LinkName;
  Shell := CreateOleObject('WScript.Shell');
  for I := 0 to 2 do begin
    Changed[I] := False;
    Owned[I] := False;
    if FileExists(Links[I]) then begin
      Link := Shell.CreateShortcut(Links[I]);
      Owned[I] := IsMine(Link.TargetPath,Link.Arguments);
      if Owned[I] and not LoadStringFromFile(Links[I],Old[I]) then RaiseException('바로 가기 백업 실패');
    end;
  end;
  HadRun := RegValueExists(HKCU,RunKey,'soritype');
  RunMine := HadRun and RegQueryStringValue(HKCU,RunKey,'soritype',OriginalRun) and OwnRun(OriginalRun);
end;

procedure SwitchLinks;
var I: Integer; Shell, Link: Variant; Wanted: Boolean;
begin
  Switched := True;
  Shell := CreateOleObject('WScript.Shell');
  for I := 0 to 2 do begin
    Wanted := Owned[I];
#ifndef Update
    if NewInstall and not FileExists(Links[I]) then Wanted := (I<2) or WizardIsTaskSelected('desktopicon');
#endif
    if Wanted then begin
      Link := Shell.CreateShortcut(Links[I]);
      Link.TargetPath := Root+'\soritype.exe';
      Link.Arguments := '';
      if not Owned[I] then begin
        Link.WorkingDirectory := Root;
        Link.IconLocation := Root+'\soritype.exe,0';
        Link.Description := 'soritype 받아쓰기: 단축키를 누른 채 말하고 떼기';
      end;
      Changed[I] := True;
      Link.Save;
    end;
  end;
  Wanted := RunMine;
#ifndef Update
  if NewInstall and not HadRun then Wanted := WizardIsTaskSelected('autostart');
#endif
  if Wanted then begin
    ChangedRun := True;
    if not RegWriteStringValue(HKCU,RunKey,'soritype','"'+Root+'\soritype.exe"') then RaiseException('자동 실행 등록 실패');
  end;
end;

procedure SaveOrRestore(const Name: String; Save: Boolean);
var FromPath, ToPath: String;
begin
  FromPath := Root+'\'+Name;
  ToPath := Work+'\old\'+Name;
  if Save then begin
    if FileExists(FromPath) and (not ForceDirectories(ExtractFileDir(ToPath)) or
       not CopyFile(FromPath,ToPath,False)) then RaiseException('이전 파일 보관 실패: '+Name);
  end else if FileExists(ToPath) and not CopyFile(ToPath,FromPath,False) then
    Log('복구 실패: '+Name);
end;
procedure BackupRust(Save: Boolean);
var F: TFindRec;
begin
  if not HasRust then exit;
  SaveOrRestore('soritype.exe',Save);
  SaveOrRestore('soritype.install',Save);
  SaveOrRestore('models\silero_vad.onnx',Save);
  if FindFirst(Work+'\runtime\*', F) then try
    repeat
      if (F.Attributes and FILE_ATTRIBUTE_DIRECTORY) = 0 then
        SaveOrRestore('runtime\'+F.Name, Save);
    until not FindNext(F);
  finally FindClose(F); end;
end;

procedure Restore(StartOld: Boolean);
var I, Rc: Integer; Target: String;
begin
  if Finished then exit;
  Finished := True;
  if Switched then begin
    for I := 0 to 2 do
      if Changed[I] then begin
        if Owned[I] then begin
          if not SaveStringToFile(Links[I],Old[I],False) then Log('바로 가기 복구 실패');
        end else DeleteFile(Links[I]);
      end;
    if ChangedRun then begin
      if HadRun then RegWriteStringValue(HKCU,RunKey,'soritype',OriginalRun)
      else RegDeleteValue(HKCU,RunKey,'soritype');
    end;
    BackupRust(False);
  end;
  if StartOld and Existing and Stopped and not CheckForMutexes('Local\voice_asr_dictate') then begin
    Target := '';
    for I := 2 downto 0 do if Owned[I] then Target := Links[I];
    if (Target = '') and HasRust then Target := Root+'\soritype.exe';
    if (Target = '') and RunMine and (not HasRust) then begin
      Target := OriginalRun;
      if Copy(Target,1,1)='"' then begin
        Delete(Target,1,1);
        Target := Copy(Target,1,Pos('"',Target)-1);
        if FileExists(Target) then
          ShellExec('',Target,'-s "'+Root+'\dictate.py"',Root,SW_SHOWNORMAL,ewNoWait,Rc);
      end;
      exit;
    end;
    if (Target <> '') and FileExists(Target) then
      ShellExec('',Target,'',Root,SW_SHOWNORMAL,ewNoWait,Rc);
  end;
end;

function InitializeSetup(): Boolean;
var Requested: String;
begin
  Relaunch := ExpandConstant('{param:relaunch|0}')='1';
  Existing := RegQueryStringValue(HKCU,UninstallKey,'InstallLocation',Root);
  Root := RemoveBackslashUnlessRoot(Root);
  Requested := ExpandConstant('{param:dir|}');
  Result := not Existing or ((Norm(Root)<>'') and ((Requested='') or (Norm(Requested)=Norm(Root))) and
    (FileExists(Root+'\dictate.py') or (FileExists(Root+'\soritype.install') and FileExists(Root+'\soritype.exe'))));
#ifdef Update
  Result := Result and Existing;
#endif
  if not Result then SuppressibleMsgBox('기존 soritype 설치 위치를 확인하세요. 신규 설치는 전체 설치 파일을 사용하세요.',mbError,MB_OK,IDOK);
end;

procedure StopTransfer(Sender: TObject);
begin
  if Fetching then begin
    Cancelled := True;
    SaveStringToFile(Work+'\cancel','stop',False);
    StopButton.Enabled := False;
  end;
end;

procedure InitializeWizard;
begin
  if Existing then WizardForm.DirEdit.Text := Root;
  DevicePage := CreateInputOptionPage(wpSelectDir,'음성 인식 장치','이 PC에서 사용할 모델 하나만 받습니다.',
    '인터넷 연결이 필요합니다. 설치한 뒤 설정에서 장치를 바꿀 수 있습니다.',True,False);
  DevicePage.Add('CPU (약 560 MB)');
  DevicePage.Add('NVIDIA GPU (CUDA 13, 모델과 라이브러리 최대 1,448 MB)');
  DevicePage.SelectedValueIndex := 0;
  Progress := CreateOutputProgressPage('soritype 준비','모델과 실행 파일을 확인합니다.');
  StopButton := TNewButton.Create(Progress);
  StopButton.Parent := Progress.Surface;
  StopButton.Top := ScaleY(115);
  StopButton.Width := ScaleX(130);
  StopButton.Caption := '다운로드 취소';
  StopButton.OnClick := @StopTransfer;
  LaunchBox := TNewCheckBox.Create(WizardForm);
  LaunchBox.Parent := WizardForm.FinishedPage;
  LaunchBox.Left := WizardForm.FinishedLabel.Left;
  LaunchBox.Top := WizardForm.FinishedLabel.Top+ScaleY(100);
  LaunchBox.Width := ScaleX(270);
  LaunchBox.Caption := '지금 실행하고 설정 열기';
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
    StopTransfer(nil);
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

procedure OnOutput(const S: String; const Error, FirstLine: Boolean);
var N, Total: Integer;
begin
  if WizardSilent or Error or (Field(S,'event')<>'progress') then exit;
  N := StrToIntDef(Field(S,'received'),0);
  Total := StrToIntDef(Field(S,'total'),0);
  Progress.SetText(Field(S,'id')+'   '+IntToStr(N div 1000000)+' / '+IntToStr(Total div 1000000)+' MB',
    '누적 '+IntToStr(StrToIntDef(Field(S,'aggregate_received'),0) div 1000000)+' MB · 시도 '+Field(S,'attempt'));
  Progress.SetProgress(N div 1024,Total div 1024);
end;

function Fetch(Mode: String): Integer;
var Args, Models: String; Rc: Integer;
begin
  DeleteFile(Work+'\cancel');
  StopButton.Enabled := True;
  Fetching := True;
  Cancelled := False;
  Models := Work+'\models';
  if Existing then Models := Root+'\models';
  Args := '--fetch --models "'+Models+'" --runtime "'+Work+'\runtime" --device '+Chosen+' --cancel-file "'+Work+'\cancel"';
  if Mode<>'' then Args := Args+' --runtime-only '+Mode;
  if not WizardSilent then Progress.Show;
  try
    if not ExecAndLogOutput(Work+'\soritype.exe',Args,Work,SW_HIDE,ewWaitUntilTerminated,Rc,@OnOutput) then Rc := 3;
    if Cancelled then Rc := 7;
    Result := Rc;
  finally
    Fetching := False;
    if not WizardSilent then Progress.Hide;
  end;
end;

function Failure(Code: Integer): String;
begin
  case Code of
    0: Result := '';
    2: Result := '설치 인자 또는 Silero 파일을 확인하세요.';
    3: Result := 'DLL 또는 실행 장치를 초기화하지 못했습니다.';
    4: Result := '기존 모델을 읽을 수 없습니다.';
    5: Result := '모델 추론 시험에 실패했습니다.';
    6: Result := '다운로드에 실패했습니다. 연결을 확인하세요.';
    7: Result := '다운로드를 취소했습니다.';
    8: Result := '장치 또는 모델 자체 시험에 실패했습니다. GPU 드라이버와 지원 범위를 확인하세요.';
    9: Result := '디스크 공간이 부족합니다.';
    10: Result := '설치 경로에 쓸 수 없습니다.';
    11: Result := 'SHA-256이 일치하지 않습니다.';
    12: Result := '패키지 구조가 올바르지 않습니다.';
    13: Result := '새 GPU 라이브러리가 필요합니다. 수동으로 업데이트하세요.';
    else Result := '설치 준비 오류 '+IntToStr(Code);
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

function PrepareToInstall(var NeedsRestart: Boolean): String;
var Rc: Integer; Args, Temp: String;
begin
  Result := '설치를 준비하지 못했습니다.';
  Finished := False;
  try
    if Existing and (Norm(ExpandConstant('{app}'))<>Norm(Root)) then begin
      Result := '등록된 설치 폴더가 다릅니다.'; exit;
    end;
    Root := RemoveBackslashUnlessRoot(ExpandConstant('{app}'));
    if NewInstall and DirExists(Root) and not DirIsEmpty(Root) then begin
      Result := '처음 설치할 때는 비어 있는 새 폴더를 선택하세요.'; exit;
    end;
    if not Extracted then begin
      Work := ExpandConstant('{tmp}\payload');
      ExtractTemporaryFiles('{app}\soritype.exe');
      ExtractTemporaryFiles('{app}\runtime\setup.cmd');
      ExtractTemporaryFiles('{app}\runtime\manifest.json');
      ExtractTemporaryFiles('{app}\runtime\setup.ps1');
      ExtractTemporaryFiles('{app}\runtime\paths.ps1');
      ExtractTemporaryFiles('{app}\runtime\msvcp140.dll');
      ExtractTemporaryFiles('{app}\runtime\msvcp140_1.dll');
      ExtractTemporaryFiles('{app}\runtime\vcruntime140.dll');
      ExtractTemporaryFiles('{app}\runtime\vcruntime140_1.dll');
      ExtractTemporaryFiles('{app}\runtime\libportaudio64bit.dll');
      ExtractTemporaryFiles('{app}\runtime\onnxruntime.dll');
      ExtractTemporaryFiles('{app}\runtime\onnxruntime_providers_shared.dll');
      ExtractTemporaryFiles('{app}\models\silero_vad.onnx');
      Temp := ExpandConstant('{tmp}\')+'{app}';
      if not RenameFile(Temp,Work) then RaiseException('임시 폴더 준비 실패');
      Extracted := True;
    end;
    Snapshot;
    HasRust := Existing and FileExists(Root+'\soritype.install') and FileExists(Root+'\soritype.exe');
    if Existing then begin
      Stopped := True;
      if not Helper(Work+'\runtime\setup.ps1','Stop') then begin Result := '기존 앱 종료 실패'; exit; end;
    end;
    if CheckForMutexes('Local\voice_asr_dictate') then begin Result := '다른 soritype 앱을 먼저 종료하세요.'; exit; end;
    Chosen := 'cpu';
    if Existing then begin
      BackupRust(True);
      if HasRust and not FileExists(Root+'\models\int8\encoder.onnx') and FileExists(Root+'\models\gpu_int8\encoder.onnx') then begin
        Chosen := 'cuda';
        Rc := Fetch('reuse');
        if (Rc=13) and not WizardSilent then
          if MsgBox('GPU 라이브러리를 최대 952 MB 받습니다. 계속할까요?',mbConfirmation,MB_YESNO or MB_DEFBUTTON2)=IDYES then Rc := Fetch('download');
      end else begin
        Args := '--self-test --device cpu --runtime "'+Work+'\runtime" --models "'+Root+'\models"';
        if not Exec(Work+'\soritype.exe',Args,Work,SW_HIDE,ewWaitUntilTerminated,Rc) then Rc := 3;
      end;
    end else begin
      if DevicePage.SelectedValueIndex=1 then Chosen := 'cuda';
      Rc := Fetch('');
      if (Chosen='cuda') and (Rc<>0) and (Rc<>7) and not WizardSilent then
        if MsgBox(Failure(Rc)+#13#10+'대신 CPU 모델을 약 560 MB 받을까요?',mbConfirmation,MB_YESNO or MB_DEFBUTTON2)=IDYES then begin
          Chosen := 'cpu';
          Rc := Fetch('');
        end;
    end;
    Result := Failure(Rc);
    if (Result='') and CheckForMutexes('Local\voice_asr_dictate') then Result := '다른 앱이 실행되었습니다. 종료한 뒤 다시 시도하세요.';
  except
    Result := GetExceptionMessage;
  end;
  if (Result<>'') and Relaunch then Restore(True);
end;

procedure Launch(Show: Boolean);
var Action: String;
begin
  Action := 'Launch';
  if Show then Action := Action+' -ShowSettings';
  if not Helper(Work+'\runtime\setup.ps1',Action) then begin
    if Existing then Restore(True) else Finished := True;
    SuppressibleMsgBox('120초 안에 soritype 준비를 확인하지 못했습니다. 기존 설치는 이전 실행 경로로 복귀합니다.',mbError,MB_OK,IDOK);
  end else Finished := True;
end;
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep=ssPostInstall then begin
    try
      SwitchLinks;
    except
      Restore(Relaunch);
      RaiseException(GetExceptionMessage);
    end;
    if Relaunch then Launch(False);
  end;
  if (CurStep=ssDone) and not Finished then begin
    if not WizardSilent and LaunchBox.Checked then Launch(True)
    else Finished := True;
  end;
end;

procedure DeinitializeSetup;
begin
  if not Finished and Stopped then Restore(Relaunch);
end;

function InitializeUninstall(): Boolean;
var RegisteredRoot: String;
begin
  Root := RemoveBackslashUnlessRoot(ExpandConstant('{app}'));
  Result := SuppressibleMsgBox('설정과 바꾸기 사전도 함께 삭제합니다. 사전을 남기려면 먼저 다른 곳에 복사하세요. 계속할까요?',mbConfirmation,MB_YESNO,IDYES)=IDYES;
  if not Result then exit;
  Result := RegQueryStringValue(HKCU,UninstallKey,'InstallLocation',RegisteredRoot) and
    (Norm(Root)=Norm(RegisteredRoot)) and FileExists(Root+'\soritype.install') and Helper(Root+'\runtime\setup.ps1','Stop');
  if not Result then SuppressibleMsgBox('설치 위치나 실행 중인 앱을 확인할 수 없습니다.',mbError,MB_OK,IDOK);
end;
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var I: Integer;
begin
  if CurUninstallStep=usUninstall then begin
    Snapshot;
    if not Helper(Root+'\runtime\setup.ps1','Remove') then RaiseException('기존 앱 또는 데이터 폴더 정리 실패');
    if RunMine then RegDeleteValue(HKCU,RunKey,'soritype');
    for I := 0 to 2 do if Owned[I] then DeleteFile(Links[I]);
  end;
end;
