@echo off
setlocal
cd /d "%~dp0"
set "LUCIDDESK_RENDER_TRACE=%~dp0render.log"
start "" /wait "%~dp0luciddesk.exe"
endlocal
