; Build with Inno Setup 6 using /DStageDir=<absolute extracted package path>.
; Define ReleaseSigning only with an externally configured OpenDiveRelease sign tool.
#ifndef PackageVersion
  #define PackageVersion "0.1.0"
#endif
#ifndef StageDir
  #error StageDir must refer to an explicitly prepared development package
#endif
[Setup]
AppId=OpenDive.Development
AppName=OpenDive
AppVersion={#PackageVersion}
DefaultDirName={localappdata}\Programs\OpenDive Development
DefaultGroupName=OpenDive Development
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#ifdef ReleaseSigning
  SignTool=OpenDiveRelease
  SignedUninstaller=yes
  OutputBaseFilename=OpenDive-Setup
#else
  OutputBaseFilename=OpenDive-Setup-Unsigned
#endif
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
Compression=lzma2
SolidCompression=yes
Uninstallable=yes
DisableProgramGroupPage=yes
[Files]
Source: "{#StageDir}\opendive.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\operator_app.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\live_bar.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\operator_voice.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\voice_audio.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\voice_live.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\voice_socket.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\voice_text.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\operator_console.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\gate-contract.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\manifest.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\START-HERE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\voice\live.py"; DestDir: "{app}\voice"; Flags: ignoreversion
Source: "{#StageDir}\voice\bridge.py"; DestDir: "{app}\voice"; Flags: ignoreversion
Source: "{#StageDir}\voice\voice_pipeline.py"; DestDir: "{app}\voice"; Flags: ignoreversion
Source: "{#StageDir}\voice\client.html"; DestDir: "{app}\voice"; Flags: ignoreversion
[InstallDelete]
Type: files; Name: "{group}\OpenDive Development.lnk"
[Tasks]
Name: "desktoplive"; Description: "Put OpenDive Live on the desktop"; Flags: unchecked
[Icons]
Name: "{group}\OpenDive"; Filename: "{code:PythonWindowedPath}"; Parameters: """{app}\operator_app.py"" ""{app}\opendive.exe"""; WorkingDir: "{app}"
Name: "{group}\OpenDive Live"; Filename: "{code:PythonWindowedPath}"; Parameters: """{app}\operator_app.py"" ""{app}\opendive.exe"" --live"; WorkingDir: "{app}"
Name: "{autodesktop}\OpenDive Live"; Filename: "{code:PythonWindowedPath}"; Parameters: """{app}\operator_app.py"" ""{app}\opendive.exe"" --live"; WorkingDir: "{app}"; Tasks: desktoplive
Name: "{group}\Read first"; Filename: "{app}\START-HERE.txt"
[Code]
var RuntimePage: TInputFileWizardPage;

function PythonWindowedPath(Param: String): String;
begin
  Result := AddBackslash(ExtractFileDir(RuntimePage.Values[0])) + 'pythonw.exe';
end;

function RuntimeValid: Boolean;
begin
  Result := FileExists(RuntimePage.Values[0]) and
    (CompareText(ExtractFileName(RuntimePage.Values[0]), 'python.exe') = 0) and
    FileExists(PythonWindowedPath(''));
end;

procedure InitializeWizard;
begin
  RuntimePage := CreateInputFilePage(wpSelectDir, 'Trusted Python runtime',
    'Choose an existing Python executable', 'Use a trusted 64-bit Python installation with Tk and a sibling pythonw.exe. Browser workflows also use its existing Playwright and Chromium installation.');
  RuntimePage.Add('Python executable:', 'Python executable (python.exe)|python.exe', '.exe');
  RuntimePage.Values[0] := ExpandConstant('{param:RUNTIME|}');
  if RuntimePage.Values[0] = '' then
    RuntimePage.Values[0] := GetPreviousData('PythonRuntime', '');
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := (CurPageID <> RuntimePage.ID) or RuntimeValid;
  if not Result then MsgBox('Select an existing trusted python.exe with a sibling pythonw.exe.', mbError, MB_OK);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not RuntimeValid then
    Result := 'The selected trusted Python runtime is missing python.exe or pythonw.exe.';
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'PythonRuntime', RuntimePage.Values[0]);
end;
