; --- Registro de NavIto como navegador predeterminado en Windows ---

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\NavItoURL" "" "NavIto Web Document"
  WriteRegStr HKCU "Software\Classes\NavItoURL" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\NavItoURL\DefaultIcon" "" "$INSTDIR\navito.exe,0"
  WriteRegStr HKCU "Software\Classes\NavItoURL\shell\open\command" "" '"$INSTDIR\navito.exe" "%1"'

  WriteRegStr HKCU "Software\Clients\StartMenuInternet\NavIto" "" "NavIto"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\NavIto\Capabilities" "ApplicationName" "NavIto Browser"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\NavIto\Capabilities" "ApplicationDescription" "Navegador rapido y transparente en Rust"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\NavIto\Capabilities" "ApplicationIcon" "$INSTDIR\navito.exe,0"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\NavIto\Capabilities\URLAssociations" "http" "NavItoURL"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\NavIto\Capabilities\URLAssociations" "https" "NavItoURL"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\NavIto\Capabilities\FileAssociations" ".html" "NavItoURL"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\NavIto\Capabilities\FileAssociations" ".htm" "NavItoURL"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\NavIto\shell\open\command" "" '"$INSTDIR\navito.exe"'

  WriteRegStr HKCU "Software\RegisteredApplications" "NavIto" "Software\Clients\StartMenuInternet\NavIto\Capabilities"
  System::Call 'Shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegValue HKCU "Software\RegisteredApplications" "NavIto"
  DeleteRegKey HKCU "Software\Clients\StartMenuInternet\NavIto"
  DeleteRegKey HKCU "Software\Classes\NavItoURL"
  System::Call 'Shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend
