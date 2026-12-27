; SoftPresenter's Windows installer (NSIS 3.08 or newer). scripts/windows-installer.sh builds it
; from the Windows package and passes:
;   VERSION      the version people see (0.9.0, 0.9.0-dev.37)
;   VIVERSION    the same as four numbers, for the file's details (0.9.0.0, 0.9.0.37)
;   SOURCE       the unpacked SoftPresenter-Windows folder
;   OUT          the installer to write
;   ICON         assets/icons/SoftPresenter.ico
;   WEBVIEW2     Microsoft's Evergreen bootstrapper for the WebView2 runtime
;   UNINSTALLER  (optional) an uninstaller built before by UNINSTALLER_ONLY and signed since, put
;                in as it is; without it the installer writes its own, unsigned
;   UNINSTALLER_ONLY  (instead of the rest) only builds the uninstaller and copies it to this
;                path, so it can be signed before it goes into the installer
;
; It installs for the one user who runs it, in %LOCALAPPDATA%\Programs\SoftPresenter, so it
; needs no administrator: the files as the package has them, a Start menu entry, a desktop icon
; if wanted, and an entry in Installed apps. The folder is the user's own, so the app's updater
; can replace the program in it. Songs, Bibles and settings are in %APPDATA%\SoftPresenter, which
; the installer never touches and the uninstaller deletes only when its box is ticked. Nothing is
; deleted through a junction or symbolic link (RemoveTree below).
;
; Command line: /S installs or uninstalls with no questions (a running SoftPresenter is closed);
; /NODESKTOP leaves out the desktop icon; the uninstaller's /DELETEDATA deletes the data folder
; too. /D=<folder>, last, installs elsewhere (for tests).

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
Name "SoftPresenter"
InstallDir "$LOCALAPPDATA\Programs\SoftPresenter"
BrandingText " "
; Windows' own font since Vista. NSIS's default is Tahoma 8, whose bold leaves a gap in "SoftPresenter".
SetFont "Segoe UI" 9
ShowInstDetails nevershow
ShowUninstDetails nevershow

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include nsDialogs.nsh
!include x64.nsh
!include StrFunc.nsh
${UnStrStr}

!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\SoftPresenter"
; The WebView2 runtime's client id (Microsoft's "Distribute your app and the WebView2 Runtime").
!define WEBVIEW2_CLIENT "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

!ifdef UNINSTALLER_ONLY
  OutFile "${UNINSTALLER_ONLY}.installer-unused.exe"
  !uninstfinalize 'cp "%1" "${UNINSTALLER_ONLY}"' = 0
!else
  OutFile "${OUT}"
  VIProductVersion "${VIVERSION}"
  !ifdef UNINSTALLER
    ; The uninstaller comes signed from outside, so none is written here.
    !pragma warning disable 6020
  !endif
!endif

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING

Var AddDesktop
Var DesktopBox
Var DeleteData
Var DeleteDataBox

Page custom ReadyPage ReadyPageLeave
!insertmacro MUI_PAGE_INSTFILES
; The picture beside the last page (make-finish-pictures.sh); FinishPicture puts the one for the
; screen's scaling in its place.
!define MUI_WELCOMEFINISHPAGE_BITMAP "${__FILEDIR__}/finish-100.bmp"
!define MUI_PAGE_CUSTOMFUNCTION_PRE FinishPicture
!define MUI_FINISHPAGE_TITLE "$(T_DONE)"
!define MUI_FINISHPAGE_TEXT "$(T_DONE_TEXT)"
!define MUI_FINISHPAGE_RUN "$INSTDIR\SoftPresenter.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(T_RUN)"
!insertmacro MUI_PAGE_FINISH

UninstPage custom un.ConfirmPage un.ConfirmPageLeave
!insertmacro MUI_UNPAGE_INSTFILES

; Windows' own language picks one of these; English otherwise.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "Ukrainian"

!ifndef UNINSTALLER_ONLY
  VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductName" "SoftPresenter"
  VIAddVersionKey /LANG=${LANG_ENGLISH} "FileDescription" "SoftPresenter installer"
  VIAddVersionKey /LANG=${LANG_ENGLISH} "FileVersion" "${VERSION}"
  VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductVersion" "${VERSION}"
  VIAddVersionKey /LANG=${LANG_ENGLISH} "CompanyName" "SoftPresenter"
  VIAddVersionKey /LANG=${LANG_ENGLISH} "LegalCopyright" "GPL-3.0-or-later"
!endif

; NSIS's own sentences for the pages above, where they say Sie or usted (the app says du and tú) or are misspelt.
; (Their buttons and the rest of its words are as NSIS has them. The last text given counts.)
!pragma warning disable 6030
LangString MUI_TEXT_INSTALLING_SUBTITLE ${LANG_GERMAN} "Einen Moment, SoftPresenter wird installiert."
LangString MUI_TEXT_INSTALLING_SUBTITLE ${LANG_SPANISH} "Espera mientras se instala SoftPresenter."
LangString MUI_TEXT_INSTALLING_SUBTITLE ${LANG_RUSSIAN} "Подождите, идёт установка SoftPresenter."
LangString MUI_TEXT_INSTALLING_SUBTITLE ${LANG_UKRAINIAN} "Зачекайте, поки триває встановлення SoftPresenter."
LangString MUI_TEXT_ABORTWARNING ${LANG_GERMAN} "Möchtest du die Installation von SoftPresenter wirklich abbrechen?"
LangString MUI_TEXT_ABORTWARNING ${LANG_SPANISH} "¿Seguro que quieres salir de la instalación de SoftPresenter?"
LangString MUI_UNTEXT_UNINSTALLING_SUBTITLE ${LANG_GERMAN} "Einen Moment, SoftPresenter wird entfernt."
LangString MUI_UNTEXT_UNINSTALLING_SUBTITLE ${LANG_SPANISH} "Espera mientras se desinstala SoftPresenter."
LangString MUI_UNTEXT_UNINSTALLING_SUBTITLE ${LANG_RUSSIAN} "Подождите, идёт удаление SoftPresenter."
LangString MUI_UNTEXT_UNINSTALLING_SUBTITLE ${LANG_UKRAINIAN} "Зачекайте, поки триває видалення SoftPresenter."
LangString ^FileError ${LANG_GERMAN} "Diese Datei konnte nicht geschrieben werden:$\r$\n$\r$\n$0$\r$\n$\r$\nWähle Abbrechen, um die Installation zu beenden,$\r$\nWiederholen, um es noch einmal zu versuchen, oder$\r$\nIgnorieren, um diese Datei auszulassen."
LangString ^FileError ${LANG_SPANISH} "No se pudo escribir este archivo:$\r$\n$\r$\n$0$\r$\n$\r$\nElige Anular para detener la instalación,$\r$\nReintentar para probar de nuevo u$\r$\nOmitir para saltar este archivo."
!pragma warning default 6030

; The words. The design session owns them (design-requests/windows-installer-2026-12-16.md).
LangString T_TITLE ${LANG_ENGLISH} "Install SoftPresenter"
LangString T_TITLE ${LANG_SPANISH} "Instalar SoftPresenter"
LangString T_TITLE ${LANG_GERMAN} "SoftPresenter installieren"
LangString T_TITLE ${LANG_RUSSIAN} "Установка SoftPresenter"
LangString T_TITLE ${LANG_UKRAINIAN} "Встановлення SoftPresenter"
LangString T_READY ${LANG_ENGLISH} "SoftPresenter is installed for you only, in your own folder:$\r$\n$INSTDIR$\r$\n$\r$\nNo administrator password is needed. Songs, Bibles and settings you already have stay as they are."
LangString T_READY ${LANG_SPANISH} "SoftPresenter se instala solo para ti, en tu propia carpeta:$\r$\n$INSTDIR$\r$\n$\r$\nNo hace falta la contraseña de administrador. Las canciones, Biblias y ajustes que ya tienes se quedan como están."
LangString T_READY ${LANG_GERMAN} "SoftPresenter wird nur für dich installiert, in deinem eigenen Ordner:$\r$\n$INSTDIR$\r$\n$\r$\nEin Administratorpasswort ist nicht nötig. Lieder, Bibeln und Einstellungen, die du schon hast, bleiben, wie sie sind."
LangString T_READY ${LANG_RUSSIAN} "SoftPresenter устанавливается только для вас, в вашу собственную папку:$\r$\n$INSTDIR$\r$\n$\r$\nПароль администратора не нужен. Песни, Библии и настройки, которые у вас уже есть, останутся как есть."
LangString T_READY ${LANG_UKRAINIAN} "SoftPresenter встановлюється лише для вас, у вашу власну папку:$\r$\n$INSTDIR$\r$\n$\r$\nПароль адміністратора не потрібен. Пісні, Біблії та налаштування, які у вас уже є, залишаться як є."
LangString T_DESKTOP ${LANG_ENGLISH} "Put SoftPresenter on the desktop"
LangString T_DESKTOP ${LANG_SPANISH} "Poner SoftPresenter en el escritorio"
LangString T_DESKTOP ${LANG_GERMAN} "SoftPresenter auf den Desktop legen"
LangString T_DESKTOP ${LANG_RUSSIAN} "Поместить SoftPresenter на рабочий стол"
LangString T_DESKTOP ${LANG_UKRAINIAN} "Розмістити SoftPresenter на робочому столі"
LangString T_RUNNING ${LANG_ENGLISH} "SoftPresenter is open. It will be closed to continue, and anything on the screens goes off.$\r$\n$\r$\nClose it now?"
LangString T_RUNNING ${LANG_SPANISH} "SoftPresenter está abierto. Se cerrará para continuar, y lo que esté en las pantallas se quitará.$\r$\n$\r$\n¿Cerrarlo ahora?"
LangString T_RUNNING ${LANG_GERMAN} "SoftPresenter ist geöffnet. Es wird geschlossen, damit es weitergehen kann, und was auf den Bildschirmen ist, wird ausgeblendet.$\r$\n$\r$\nJetzt schließen?"
LangString T_RUNNING ${LANG_RUSSIAN} "SoftPresenter открыт. Чтобы продолжить, он будет закрыт, и всё, что на экранах, уберётся.$\r$\n$\r$\nЗакрыть его сейчас?"
LangString T_RUNNING ${LANG_UKRAINIAN} "SoftPresenter відкрито. Щоб продовжити, його буде закрито, і все, що на екранах, зникне.$\r$\n$\r$\nЗакрити його зараз?"
LangString T_STILL ${LANG_ENGLISH} "SoftPresenter is still open. Close it, then choose Retry.$\r$\n$\r$\nIf you see no window to close, it may still be starting or closing: wait a minute, then choose Retry. If that doesn't help, restart the computer and run this again."
LangString T_STILL ${LANG_SPANISH} "SoftPresenter sigue abierto. Ciérralo y elige Reintentar.$\r$\n$\r$\nSi no ves ninguna ventana que cerrar, puede que todavía se esté abriendo o cerrando: espera un minuto y elige Reintentar. Si no sirve, reinicia el ordenador y ejecuta esto de nuevo."
LangString T_STILL ${LANG_GERMAN} "SoftPresenter ist noch geöffnet. Schließe es und wähle dann Wiederholen.$\r$\n$\r$\nWenn du kein Fenster zum Schließen siehst, startet es vielleicht noch oder wird gerade beendet: Warte eine Minute und wähle dann Wiederholen. Hilft das nicht, starte den Computer neu und führe dies noch einmal aus."
LangString T_STILL ${LANG_RUSSIAN} "SoftPresenter всё ещё открыт. Закройте его, затем нажмите «Повторить».$\r$\n$\r$\nЕсли окна, которое можно закрыть, не видно, возможно, он ещё запускается или закрывается: подождите минуту и нажмите «Повторить». Если это не поможет, перезагрузите компьютер и запустите эту программу снова."
LangString T_STILL ${LANG_UKRAINIAN} "SoftPresenter досі відкрито. Закрийте його, потім натисніть «Повторити».$\r$\n$\r$\nЯкщо вікна, яке можна закрити, не видно, можливо, він ще запускається або закривається: зачекайте хвилину й натисніть «Повторити». Якщо це не допоможе, перезавантажте комп'ютер і запустіть цю програму знову."
LangString T_NEEDS64 ${LANG_ENGLISH} "SoftPresenter needs 64-bit Windows 10 or 11."
LangString T_NEEDS64 ${LANG_SPANISH} "SoftPresenter necesita Windows 10 u 11 de 64 bits."
LangString T_NEEDS64 ${LANG_GERMAN} "SoftPresenter braucht Windows 10 oder 11 (64 Bit)."
LangString T_NEEDS64 ${LANG_RUSSIAN} "Для SoftPresenter нужна 64-битная Windows 10 или 11."
LangString T_NEEDS64 ${LANG_UKRAINIAN} "Для SoftPresenter потрібна 64-бітна Windows 10 або 11."
LangString T_WEBVIEW2 ${LANG_ENGLISH} "Installing Microsoft Edge WebView2 (for web pages on slides)..."
LangString T_WEBVIEW2 ${LANG_SPANISH} "Instalando Microsoft Edge WebView2 (para páginas web en diapositivas)..."
LangString T_WEBVIEW2 ${LANG_GERMAN} "Microsoft Edge WebView2 wird installiert (für Webseiten auf Folien)..."
LangString T_WEBVIEW2 ${LANG_RUSSIAN} "Устанавливается Microsoft Edge WebView2 (для веб-страниц на слайдах)..."
LangString T_WEBVIEW2 ${LANG_UKRAINIAN} "Встановлюється Microsoft Edge WebView2 (для вебсторінок на слайдах)..."
LangString T_WEBVIEW2_FAILED ${LANG_ENGLISH} "Microsoft Edge WebView2 couldn't be installed. SoftPresenter works without it, but web pages on slides won't show until it is installed."
LangString T_WEBVIEW2_FAILED ${LANG_SPANISH} "No se pudo instalar Microsoft Edge WebView2. SoftPresenter funciona sin él, pero las páginas web en las diapositivas no se verán hasta que esté instalado."
LangString T_WEBVIEW2_FAILED ${LANG_GERMAN} "Microsoft Edge WebView2 konnte nicht installiert werden. SoftPresenter funktioniert ohne, aber Webseiten auf Folien erscheinen erst, wenn es installiert ist."
LangString T_WEBVIEW2_FAILED ${LANG_RUSSIAN} "Не удалось установить Microsoft Edge WebView2. SoftPresenter работает и без него, но веб-страницы на слайдах не будут показываться, пока он не установлен."
LangString T_WEBVIEW2_FAILED ${LANG_UKRAINIAN} "Не вдалося встановити Microsoft Edge WebView2. SoftPresenter працює й без нього, але вебсторінки на слайдах не показуватимуться, доки його не встановлено."
LangString T_DONE ${LANG_ENGLISH} "SoftPresenter is installed"
LangString T_DONE ${LANG_SPANISH} "SoftPresenter está instalado"
LangString T_DONE ${LANG_GERMAN} "SoftPresenter ist installiert"
LangString T_DONE ${LANG_RUSSIAN} "SoftPresenter установлен"
LangString T_DONE ${LANG_UKRAINIAN} "SoftPresenter встановлено"
LangString T_DONE_TEXT ${LANG_ENGLISH} "Open it to set up your languages, songs and screens."
LangString T_DONE_TEXT ${LANG_SPANISH} "Ábrelo para configurar tus idiomas, canciones y pantallas."
LangString T_DONE_TEXT ${LANG_GERMAN} "Öffne es, um deine Sprachen, Lieder und Bildschirme einzurichten."
LangString T_DONE_TEXT ${LANG_RUSSIAN} "Откройте его, чтобы настроить языки, песни и экраны."
LangString T_DONE_TEXT ${LANG_UKRAINIAN} "Відкрийте його, щоб налаштувати мови, пісні та екрани."
LangString T_RUN ${LANG_ENGLISH} "Open SoftPresenter"
LangString T_RUN ${LANG_SPANISH} "Abrir SoftPresenter"
LangString T_RUN ${LANG_GERMAN} "SoftPresenter öffnen"
LangString T_RUN ${LANG_RUSSIAN} "Открыть SoftPresenter"
LangString T_RUN ${LANG_UKRAINIAN} "Відкрити SoftPresenter"
LangString T_UN_TITLE ${LANG_ENGLISH} "Uninstall SoftPresenter"
LangString T_UN_TITLE ${LANG_SPANISH} "Desinstalar SoftPresenter"
LangString T_UN_TITLE ${LANG_GERMAN} "SoftPresenter deinstallieren"
LangString T_UN_TITLE ${LANG_RUSSIAN} "Удаление SoftPresenter"
LangString T_UN_TITLE ${LANG_UKRAINIAN} "Видалення SoftPresenter"
LangString T_UN_TEXT ${LANG_ENGLISH} "SoftPresenter is removed from this computer. Your songs, Bibles, settings and everything else SoftPresenter keeps stay in $APPDATA\SoftPresenter unless you tick the box."
LangString T_UN_TEXT ${LANG_SPANISH} "SoftPresenter se quita de este ordenador. Tus canciones, Biblias, ajustes y todo lo demás que guarda SoftPresenter se quedan en $APPDATA\SoftPresenter, salvo que marques la casilla."
LangString T_UN_TEXT ${LANG_GERMAN} "SoftPresenter wird von diesem Computer entfernt. Deine Lieder, Bibeln, Einstellungen und alles andere, was SoftPresenter aufbewahrt, bleiben in $APPDATA\SoftPresenter, außer du setzt das Häkchen."
LangString T_UN_TEXT ${LANG_RUSSIAN} "SoftPresenter удаляется с этого компьютера. Ваши песни, Библии, настройки и всё остальное, что хранит SoftPresenter, остаются в $APPDATA\SoftPresenter, если вы не отметите флажок."
LangString T_UN_TEXT ${LANG_UKRAINIAN} "SoftPresenter видаляється з цього комп'ютера. Ваші пісні, Біблії, налаштування та все інше, що зберігає SoftPresenter, залишаються в $APPDATA\SoftPresenter, якщо ви не позначите прапорець."
LangString T_UN_DELETE ${LANG_ENGLISH} "Also delete my songs, Bibles and settings"
LangString T_UN_DELETE ${LANG_SPANISH} "Borrar también mis canciones, Biblias y ajustes"
LangString T_UN_DELETE ${LANG_GERMAN} "Auch meine Lieder, Bibeln und Einstellungen löschen"
LangString T_UN_DELETE ${LANG_RUSSIAN} "Удалить также мои песни, Библии и настройки"
LangString T_UN_DELETE ${LANG_UKRAINIAN} "Видалити також мої пісні, Біблії та налаштування"

; A SoftPresenter running from this folder (its program can't be opened for writing while it
; runs; a copy anywhere else is left alone): asked first, then closed through its own control
; socket (`menu Quit`, as the app's menu does), then the person is asked to close it.
!macro CLOSE_RUNNING UN
Function ${UN}IsRunning
  StrCpy $0 1
  IfFileExists "$INSTDIR\SoftPresenter.exe" 0 free
  ClearErrors
  FileOpen $1 "$INSTDIR\SoftPresenter.exe" a
  IfErrors 0 +3
    StrCpy $0 0
    Goto free
  FileClose $1
  free:
  Push $0 ; 0 while it runs
FunctionEnd
Function ${UN}CloseRunning
  retry:
  Call ${UN}IsRunning
  Pop $0
  StrCmp $0 0 0 done
  MessageBox MB_OKCANCEL|MB_ICONINFORMATION "$(T_RUNNING)" /SD IDOK IDOK close
  Abort
  close:
  nsExec::ExecToStack '"$INSTDIR\SoftPresenter.exe" menu Quit'
  Pop $0
  Pop $0
  StrCpy $2 0
  wait:
    Sleep 1000
    Call ${UN}IsRunning
    Pop $0
    StrCmp $0 0 0 done
    IntOp $2 $2 + 1
    IntCmp $2 30 0 wait 0
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(T_STILL)" /SD IDCANCEL IDRETRY retry
  Abort
  done:
FunctionEnd
!macroend
!insertmacro CLOSE_RUNNING ""
!insertmacro CLOSE_RUNNING "un."

; Deletes a folder and everything in it, as RMDir /r does, but never what a junction or symbolic
; link in it points at. NSIS's RMDir /r goes through a junction: one inside Backgrounds, or in
; the data folder, pointing at another folder, had that folder's files deleted too (seen on
; Windows 11 with NSIS 3.13). Here anything marked as a reparse point (a junction or a symbolic
; link), or a folder that is itself one, is removed as a link: RMDir and Delete take away only
; the link. The folder's path is passed on the stack.
!macro REMOVE_TREE UN
Function ${UN}RemoveTree
  Exch $0
  Push $1
  Push $2
  Push $3
  ${GetFileAttributes} "$0" "REPARSE_POINT" $3
  ${If} $3 == 1
    RMDir "$0"
    Delete "$0"
  ${ElseIf} ${FileExists} "$0\*.*"
    FindFirst $1 $2 "$0\*.*"
    ${DoWhile} $2 != ""
      ${If} $2 != "."
      ${AndIf} $2 != ".."
        ${GetFileAttributes} "$0\$2" "DIRECTORY" $3
        ${If} $3 == 1
          Push "$0\$2"
          Call ${UN}RemoveTree
        ${Else}
          Delete "$0\$2"
        ${EndIf}
      ${EndIf}
      FindNext $1 $2
    ${Loop}
    FindClose $1
    RMDir "$0"
  ${EndIf}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
!ifndef UNINSTALLER_ONLY
  !insertmacro REMOVE_TREE ""
!endif
!insertmacro REMOVE_TREE "un."
!macro RMDIR_TREE UN PATH
  Push "${PATH}"
  Call ${UN}RemoveTree
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "$(T_NEEDS64)" /SD IDOK
    Abort
  ${EndIf}
  SetShellVarContext current
  StrCpy $AddDesktop ${BST_CHECKED}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/NODESKTOP" $1
  ${IfNot} ${Errors}
    StrCpy $AddDesktop ${BST_UNCHECKED}
  ${EndIf}
FunctionEnd

Function FinishPicture
  System::Call 'user32::GetDC(p 0) p .r0'
  System::Call 'gdi32::GetDeviceCaps(p r0, i 90) i .r1' ; dots an inch: 96 at 100 %
  System::Call 'user32::ReleaseDC(p 0, p r0)'
  ${If} $1 > 144
    File "/oname=$PLUGINSDIR\modern-wizard.bmp" "${__FILEDIR__}/finish-200.bmp"
  ${ElseIf} $1 > 120
    File "/oname=$PLUGINSDIR\modern-wizard.bmp" "${__FILEDIR__}/finish-150.bmp"
  ${ElseIf} $1 > 96
    File "/oname=$PLUGINSDIR\modern-wizard.bmp" "${__FILEDIR__}/finish-125.bmp"
  ${EndIf}
FunctionEnd

Function ReadyPage
  !insertmacro MUI_HEADER_TEXT "$(T_TITLE)" ""
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 70u "$(T_READY)"
  Pop $0
  ${NSD_CreateCheckbox} 0 80u 100% 12u "$(T_DESKTOP)"
  Pop $DesktopBox
  ${NSD_SetState} $DesktopBox $AddDesktop
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(^InstallBtn)"
  nsDialogs::Show
FunctionEnd

Function ReadyPageLeave
  ${NSD_GetState} $DesktopBox $AddDesktop
  Call CloseRunning
FunctionEnd

!ifndef UNINSTALLER_ONLY
; The WebView2 runtime, which web pages on slides need: Windows 11 has it, and so has a Windows
; 10 that Edge keeps up to date. Where it is missing, Microsoft's Evergreen bootstrapper installs
; it (as Microsoft lets apps do); without it everything else still works.
Function WebView2
  SetRegView 32
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
  ${EndIf}
  ${If} $0 != ""
  ${AndIf} $0 != "0.0.0.0"
    DetailPrint "WebView2 $0"
    Return
  ${EndIf}
  DetailPrint "$(T_WEBVIEW2)"
  InitPluginsDir
  File "/oname=$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" "${WEBVIEW2}"
  ExecWait '"$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" /silent /install' $1
  ${If} $1 != 0
    DetailPrint "WebView2: $1"
    MessageBox MB_ICONINFORMATION "$(T_WEBVIEW2_FAILED)" /SD IDOK
  ${EndIf}
FunctionEnd
!endif

Section "SoftPresenter"
  ${If} ${Silent}
    Call CloseRunning
  ${EndIf}
  SetOutPath "$INSTDIR"
  !ifndef UNINSTALLER_ONLY
    ; What an earlier version left that this one may no longer have (only in a folder this
    ; installer made: /D may point anywhere).
    ${If} ${FileExists} "$INSTDIR\uninstall.exe"
      !insertmacro RMDIR_TREE "" "$INSTDIR\Backgrounds"
      !insertmacro RMDIR_TREE "" "$INSTDIR\Licences"
    ${EndIf}
    Delete "$INSTDIR\SoftPresenter.old.exe"
    File /r "${SOURCE}/*"
    !ifdef UNINSTALLER
      File "/oname=$INSTDIR\uninstall.exe" "${UNINSTALLER}"
    !else
      WriteUninstaller "$INSTDIR\uninstall.exe"
    !endif
    Call WebView2
  !else
    WriteUninstaller "$INSTDIR\uninstall.exe"
  !endif

  CreateShortCut "$SMPROGRAMS\SoftPresenter.lnk" "$INSTDIR\SoftPresenter.exe" "" "$INSTDIR\SoftPresenter.exe" 0
  ${If} $AddDesktop == ${BST_CHECKED}
    CreateShortCut "$DESKTOP\SoftPresenter.lnk" "$INSTDIR\SoftPresenter.exe" "" "$INSTDIR\SoftPresenter.exe" 0
  ${Else}
    Delete "$DESKTOP\SoftPresenter.lnk"
  ${EndIf}

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "SoftPresenter"
  !ifndef UNINSTALLER_ONLY
    WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  !endif
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "SoftPresenter"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\SoftPresenter.exe,0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://softpresenter.com"
  WriteRegStr HKCU "${UNINST_KEY}" "HelpLink" "https://github.com/esraell/SoftPresenter/issues"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"
SectionEnd

; --- The uninstaller ---------------------------------------------------------------------------

Function un.onInit
  SetShellVarContext current
  StrCpy $DeleteData ${BST_UNCHECKED}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/DELETEDATA" $1
  ${IfNot} ${Errors}
    StrCpy $DeleteData ${BST_CHECKED}
  ${EndIf}
FunctionEnd

Function un.ConfirmPage
  !insertmacro MUI_HEADER_TEXT "$(T_UN_TITLE)" ""
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 50u "$(T_UN_TEXT)"
  Pop $0
  ${NSD_CreateCheckbox} 0 60u 100% 12u "$(T_UN_DELETE)"
  Pop $DeleteDataBox
  ${NSD_SetState} $DeleteDataBox $DeleteData
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(^UninstallBtn)"
  nsDialogs::Show
FunctionEnd

Function un.ConfirmPageLeave
  ${NSD_GetState} $DeleteDataBox $DeleteData
  Call un.CloseRunning
FunctionEnd

; Whether the sp command (Settings, Command line) runs this copy: its batch file names this
; program. Leaves 1 or 0 on the stack.
Function un.SpRunsThisCopy
  StrCpy $R1 0
  ClearErrors
  FileOpen $R0 "$LOCALAPPDATA\SoftPresenter\bin\sp.cmd" r
  IfErrors done
  loop:
    ClearErrors
    FileRead $R0 $R2
    IfErrors close
    ${UnStrStr} $R3 $R2 "$INSTDIR\SoftPresenter.exe"
    StrCmp $R3 "" loop
    StrCpy $R1 1
  close:
  FileClose $R0
  done:
  Push $R1
FunctionEnd

Section "Uninstall"
  ${If} ${Silent}
    Call un.CloseRunning
  ${EndIf}
  ; The sp command, when it is this copy's: the app takes it off the user's PATH itself. Then it
  ; is forgotten, so that installing again puts it back.
  Call un.SpRunsThisCopy
  Pop $0
  ${If} $0 == 1
  ${AndIf} ${FileExists} "$INSTDIR\SoftPresenter.exe"
    nsExec::ExecToStack '"$INSTDIR\SoftPresenter.exe" remove-cli'
    Pop $0
    Pop $1
    DetailPrint "sp: $1"
    Delete "$APPDATA\SoftPresenter\sp-command.txt"
  ${EndIf}

  ; The package's files, by name (never the whole folder, which /D may have put anywhere), and
  ; what the updater leaves.
  Delete "$INSTDIR\SoftPresenter.exe"
  Delete "$INSTDIR\SoftPresenter.old.exe"
  Delete "$INSTDIR\ffmpeg.exe"
  Delete "$INSTDIR\ffprobe.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\READ ME.txt"
  !insertmacro RMDIR_TREE "un." "$INSTDIR\Backgrounds"
  !insertmacro RMDIR_TREE "un." "$INSTDIR\Licences"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\SoftPresenter.lnk"
  Delete "$DESKTOP\SoftPresenter.lnk"
  DeleteRegKey HKCU "${UNINST_KEY}"

  ; What the app keeps for itself in this user's local folder, which it makes again: its copy of
  ; FFmpeg, the control socket's folder, its packed copy of the song files, the sp command's
  ; folder.
  !insertmacro RMDIR_TREE "un." "$LOCALAPPDATA\SoftPresenter\ffmpeg"
  !insertmacro RMDIR_TREE "un." "$LOCALAPPDATA\SoftPresenter\ffmpeg.next"
  !insertmacro RMDIR_TREE "un." "$LOCALAPPDATA\SoftPresenter\ffmpeg.part"
  !insertmacro RMDIR_TREE "un." "$LOCALAPPDATA\SoftPresenter\control"
  Delete "$LOCALAPPDATA\SoftPresenter\songs-at-start.cache"
  Delete "$LOCALAPPDATA\SoftPresenter\songs-at-start.part"
  RMDir "$LOCALAPPDATA\SoftPresenter\bin"
  RMDir "$LOCALAPPDATA\SoftPresenter"

  ${If} $DeleteData == ${BST_CHECKED}
    ; A data folder that is itself a link (moved elsewhere by its owner) loses only the link.
    !insertmacro RMDIR_TREE "un." "$APPDATA\SoftPresenter"
  ${EndIf}
SectionEnd
