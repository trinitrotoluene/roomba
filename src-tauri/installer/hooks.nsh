; What Tauri's own template for the installer lets us change (tauri.conf.json has the rest).
; It includes this file before it defines PRODUCTNAME and declares its variables: only macros may use those.

!define MUI_HEADERIMAGE_RIGHT
!define MUI_CUSTOMFUNCTION_GUIINIT BeforeFirstPage

; 1 when there is a desktop shortcut, or was before this installer uninstalled the old version
Var HadDesktopShortcut
; 1 while the template's own wish for a desktop shortcut is held off, and /NS as it was given
Var HoldingShortcuts
Var GivenNoShortcutMode
; What Windows starts for the player: nothing if empty. Uninstalling the old version takes it away as well.
Var StartedWithWindows
!define STARTED_WITH_WINDOWS "Software\Microsoft\Windows\CurrentVersion\Run"

!macro NSIS_HOOK_PREFINISHPAGE
  ; The desktop shortcut is offered, not ticked.
  !define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
  ; The last page comes by itself once all is installed, unless something failed.
  !undef MUI_FINISHPAGE_NOAUTOCLOSE

  ; Before the first page, as the page about an old version may uninstall it, shortcuts included.
  Function LookForDesktopShortcut
    ${If} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      StrCpy $HadDesktopShortcut 1
    ${EndIf}
    ${If} $StartedWithWindows == ""
      ReadRegStr $StartedWithWindows HKCU "${STARTED_WITH_WINDOWS}" "${PRODUCTNAME}"
    ${EndIf}
  FunctionEnd

  ; Over a copy that is as old or older, only the progress shows and then the program starts, as /P /UPDATE /R would: the
  ; template then keeps the folder, closes a running copy and uninstalls nothing. Its window stays open if that fails.
  ; With /D= the player means another folder. An installer without windows (/S) never comes here.
  Function BeforeFirstPage
    Call LookForDesktopShortcut
    ${If} $PassiveMode <> 1
    ${AndIf} $CmdLineInstallDir == ""
      ReadRegStr $ExistingVersion SHCTX "${UNINSTKEY}" "DisplayVersion"
      ${If} $ExistingVersion != ""
      ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
        nsis_tauri_utils::SemverCompare "${VERSION}" $ExistingVersion
        Pop $VersionCompareResult
        ${If} $VersionCompareResult >= 0
          StrCpy $PassiveMode 1
          StrCpy $UpdateMode 1
          ; The template looks for /R here once all is installed.
          StrCpy $CMDLINE "$CMDLINE /R"
        ${EndIf}
      ${EndIf}
    ${EndIf}
  FunctionEnd

  ; An update that fails leaves the player without the program, which ended for it: what is there starts again. It finds that
  ; it is still the old version, and says so.
  Function .onInstFailed
    ${If} $UpdateMode = 1
    ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
    ${EndIf}
  FunctionEnd
!macroend

; Without the last page (/S and /P) the template makes a desktop shortcut that nobody asked for. Only /NS stops it, and
; that stops the start menu's too: so it is set here, and the start menu's shortcut made below.
!macro NSIS_HOOK_PREINSTALL
  ; A silent installer has no window, so it hasn't looked yet.
  Call LookForDesktopShortcut
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${If} $HadDesktopShortcut <> 1
      StrCpy $HoldingShortcuts 1
      StrCpy $GivenNoShortcutMode $NoShortcutMode
      StrCpy $NoShortcutMode 1
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $HoldingShortcuts = 1
    StrCpy $NoShortcutMode $GivenNoShortcutMode
    Call CreateOrUpdateStartMenuShortcut
  ${EndIf}
  ; Uninstalling the old version took it away.
  ${If} $HadDesktopShortcut = 1
  ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
    Call CreateOrUpdateDesktopShortcut
  ${EndIf}
  ${If} $StartedWithWindows != ""
    WriteRegStr HKCU "${STARTED_WITH_WINDOWS}" "${PRODUCTNAME}" $StartedWithWindows
  ${EndIf}
!macroend
