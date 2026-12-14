@echo off
setlocal
chcp 65001 >nul

echo ============================================================
echo  RemoteControl - Build Windows Installers (.exe / .msi / Portable)
echo  Usage: scripts\build-windows-installers.bat [-Format all^|exe^|msi^|portable] [-SkipCargoBuild]
echo ============================================================
echo.

powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0build-windows-installers.ps1" %*
set "EXIT_CODE=%ERRORLEVEL%"

echo.
if "%EXIT_CODE%"=="0" (
    echo [OK] Build finished. Output directory: %~dp0..\dist\windows
) else (
    echo [ERROR] Build failed with exit code %EXIT_CODE%.
)

if "%~1"=="" call :maybe_pause
endlocal & exit /b %EXIT_CODE%

:maybe_pause
if defined CI exit /b 0
if defined RC_NO_PAUSE exit /b 0
setlocal EnableDelayedExpansion
set "CL=!CMDCMDLINE!"
set "CL_CLEAN=!CL:"=#!"
if /i "!CL_CLEAN:/c=!"=="!CL_CLEAN!" (
    endlocal
    exit /b 0
)
if not "!CL_CLEAN:##=!"=="!CL_CLEAN!" pause
endlocal
exit /b 0
