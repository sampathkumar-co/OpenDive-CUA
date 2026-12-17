; Build with Inno Setup 6 using /DStageDir=<absolute extracted package path>.
; Development installer only: no signing certificate or dependency bundling.
#ifndef StageDir
  #error StageDir must refer to an explicitly prepared development package
#endif
[Setup]
AppId=OpenDive.Development
AppName=OpenDive Development
AppVersion=0.1.0
DefaultDirName={localappdata}\Programs\OpenDive Development
DefaultGroupName=OpenDive Development
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputBaseFilename=OpenDive-Development-Unsigned
Compression=lzma2
SolidCompression=yes
Uninstallable=yes
DisableProgramGroupPage=yes
[Files]
Source: "{#StageDir}\opendive.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\operator_console.py"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\gate-contract.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\manifest.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\START-HERE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\voice\live.py"; DestDir: "{app}\voice"; Flags: ignoreversion
Source: "{#StageDir}\voice\bridge.py"; DestDir: "{app}\voice"; Flags: ignoreversion
Source: "{#StageDir}\voice\voice_pipeline.py"; DestDir: "{app}\voice"; Flags: ignoreversion
Source: "{#StageDir}\voice\client.html"; DestDir: "{app}\voice"; Flags: ignoreversion
[Icons]
Name: "{group}\OpenDive Development"; Filename: "{code:PythonPath}"; Parameters: """{app}\operator_console.py"" ""{app}\opendive.exe"""; WorkingDir: "{app}"
Name: "{group}\Read first"; Filename: "{app}\START-HERE.txt"
[Code]
var RuntimePage: TInputFileWizardPage;
procedure InitializeWizard;
begin
  RuntimePage := CreateInputFilePage(wpSelectDir, 'Trusted Python runtime',
    'Choose an existing Python executable', 'Use a trusted 64-bit Python installation with Tk, Playwright and Chromium already prepared. This installer does not download or launch anything.');
  RuntimePage.Add('Python executable:', 'Python executable (python.exe)|python.exe', '.exe');
end;
function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if CurPageID = RuntimePage.ID then begin
    Result := FileExists(RuntimePage.Values[0]) and
      (CompareText(ExtractFileName(RuntimePage.Values[0]), 'python.exe') = 0);
    if not Result then MsgBox('Select an existing trusted python.exe.', mbError, MB_OK);
  end;
end;
function PythonPath(Param: String): String;
begin
  Result := RuntimePage.Values[0];
end;
