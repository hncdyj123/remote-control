@echo off
setlocal
chcp 65001 >nul

echo ============================================================
echo  RemoteControl - Build Android APK
echo  Usage: scripts\build-android-apk.bat [-Abi arm64-v8a^|all] [-SkipRustBuild] [-DebugApk]
echo ============================================================
echo.

powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0build-android-apk.ps1" %*
set "EXIT_CODE=%ERRORLEVEL%"

echo.
if "%EXIT_CODE%"=="0" (
    echo [OK] Android APK build finished. Output directory: %~dp0..\dist\mobile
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
