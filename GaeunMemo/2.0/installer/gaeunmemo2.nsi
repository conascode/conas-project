; GaeunMemo 2 installer (report §16.3, P7 stage 1: side by side with v1.1).
;
; Per-user install (no administrator rights) into %LOCALAPPDATA%\GaeunMemo2. v1.1 is not
; touched: its folder, its Run value "gaeunmemo" and its data stay. GaeunMemo 2 keeps its
; data in %APPDATA%\gaeunmemo2-dev and its own Run value "GaeunMemo2-dev", which the app
; itself points at the installed exe on its first start (F-35). The installer never writes
; the Run value; the uninstaller removes it only when it points into the install folder.
; Notes are never deleted.
;
; Build:  python -I installer/build.py   (makensis /INPUTCHARSET UTF8 /DVERSION= /DEXE= /DOUT=)

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
; 16 MB dictionary: the 8 MB build of 2.0.0-p7.2 was flagged by Defender's machine-learning
; heuristic (Trojan:Win32/Wacatac.H!ml) while the exe inside scanned clean — a false positive
; on that exact byte pattern; re-scan every build (MpCmdRun -Scan -ScanType 3 -File ...)
SetCompressorDictSize 16

!ifndef VERSION
  !error "VERSION is not set (/DVERSION=...)"
!endif
!ifndef EXE
  !error "EXE is not set (/DEXE=...)"
!endif
!ifndef OUT
  !define OUT "GaeunMemo2-${VERSION}-setup.exe"
!endif

!define APP "GaeunMemo 2"
!define APPEXE "gaeunmemo2.exe"
!define SESSION_CLASS "GaeunMemo2Session"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\GaeunMemo2"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define RUN_VALUE "GaeunMemo2-dev"

Name "${APP}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\GaeunMemo2"
BrandingText "${APP} ${VERSION}"
VIProductVersion "2.0.0.14"
VIAddVersionKey /LANG=1042 "ProductName" "${APP}"
VIAddVersionKey /LANG=1042 "FileDescription" "${APP} 설치"
VIAddVersionKey /LANG=1042 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1042 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1042 "CompanyName" "GaeunMemo"
VIAddVersionKey /LANG=1042 "LegalCopyright" "GaeunMemo"

!include "MUI2.nsh"
!include "WinMessages.nsh"
!include "StrFunc.nsh"
${UnStrLoc}

!define MUI_ICON "..\icons\gaeunmemo.ico"
!define MUI_UNICON "..\icons\gaeunmemo.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APPEXE}"
!define MUI_FINISHPAGE_RUN_TEXT "${APP} 실행"

!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Korean"

; Every running GaeunMemo 2 is asked to end (WM_CLOSE to its hidden session window: the app
; saves what was typed, removes its tray icon and ends — the same path as tray 종료), then
; we wait until no session window is left. v1.1 has another window class and is not touched.
!macro CLOSE_RUNNING UN
Function ${UN}CloseRunning
  StrCpy $1 0
  loop:
    FindWindow $0 "${SESSION_CLASS}" ""
    StrCmp $0 0 done
    IntCmp $1 0 0 0 waiting
      DetailPrint "실행 중인 ${APP}을(를) 저장하고 끝내는 중…"
    waiting:
    SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=5000
    Sleep 200
    IntOp $1 $1 + 1
    IntCmp $1 75 0 loop 0
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP}이(가) 끝나지 않았어요. 트레이 아이콘에서 종료한 뒤 다시 시도를 누르세요." IDRETRY retry
      Abort
    retry:
      StrCpy $1 1
      Goto loop
  done:
FunctionEnd
!macroend
!insertmacro CLOSE_RUNNING ""
!insertmacro CLOSE_RUNNING "un."

Section "${APP}" SecMain
  SectionIn RO
  Call CloseRunning
  SetOutPath "$INSTDIR"
  ; a file still locked a moment after the app ended: retry instead of failing
  SetOverwrite try
  File /oname=${APPEXE} "${EXE}"
  SetOverwrite on
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${APPEXE}" "" "$INSTDIR\${APPEXE}" 0

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "GaeunMemo"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APPEXE},0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" 2300
SectionEnd

Section "Uninstall"
  Call un.CloseRunning
  Delete "$INSTDIR\${APPEXE}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  DeleteRegKey HKCU "${UNINST_KEY}"
  ; the autostart value only if it starts this installed copy (a development copy elsewhere
  ; keeps its own)
  ReadRegStr $0 HKCU "${RUN_KEY}" "${RUN_VALUE}"
  StrCmp $0 "" run_done
  ${UnStrLoc} $1 $0 "$INSTDIR\${APPEXE}" ">"
  StrCmp $1 "" run_done
    DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"
  run_done:
  DetailPrint "메모는 지우지 않았어요: $APPDATA\gaeunmemo2-dev"
SectionEnd
