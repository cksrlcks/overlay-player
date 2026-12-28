; The app always needs admin rights and the installer already has them, so start it directly:
; Tauri's default starts it as the normal user, which Windows refuses for such an app.
!macro NSIS_HOOK_PREFINISHPAGE
  !undef MUI_FINISHPAGE_RUN
  !undef MUI_FINISHPAGE_RUN_FUNCTION
  !define MUI_FINISHPAGE_RUN "$INSTDIR\${MAINBINARYNAME}.exe"
!macroend
