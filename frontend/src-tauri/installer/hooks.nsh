; Cascade installer hooks. "Open models in Cascade" on folders is now a part chosen on the components page
; (installer.nsi); the hooks clear the entries of the app's earlier name and remove the folder entries on uninstall.

!macro NSIS_HOOK_POSTINSTALL
  ; The entries of the app's earlier name go.
  DeleteRegKey HKCU "Software\Classes\Directory\shell\SnowOpenModels"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\SnowOpenModels"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\CerebrasOpenModels"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\CerebrasOpenModels"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "Software\Classes\Directory\shell\CascadeOpenModels"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\CascadeOpenModels"
!macroend
