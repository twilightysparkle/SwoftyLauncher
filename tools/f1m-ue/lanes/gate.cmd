@echo off
rem gate.cmd <lane>: the forced command of a lane's key (setup.ps1). push and pull stream a tar through native tar,
rem since PowerShell does not pass ssh's stdin on; gate.ps1 checks their paths (-Plan) and does everything else.
setlocal
set "PLAN=none"
for /f "usebackq tokens=1,2,3 delims=|" %%a in (`powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File C:\f1m\tools\lanes\gate.ps1 -Lane %1 -Plan ^<NUL`) do (
    set "PLAN=%%a"
    set "P1=%%b"
    set "P2=%%c"
)
if "%PLAN%"=="push" goto push
if "%PLAN%"=="pull" goto pull
if "%PLAN%"=="fail" goto fail
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File C:\f1m\tools\lanes\gate.ps1 -Lane %1 <NUL
exit /b %ERRORLEVEL%
:push
tar -xf - -C "%P1%"
exit /b %ERRORLEVEL%
:pull
tar -cf - -C "%P1%" "%P2%"
exit /b %ERRORLEVEL%
:fail
echo uelane: %P1% 1>&2
exit /b 2
