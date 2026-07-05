; Kill running Absensi Tracker process before install/uninstall
!macro NSIS_HOOK_PREINSTALL
  ExecWait 'taskkill /F /IM "Absensi Tracker.exe"'
  Sleep 1000
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ExecWait 'taskkill /F /IM "Absensi Tracker.exe"'
  Sleep 1000
!macroend
