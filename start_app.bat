@echo off
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
echo Starting Better Roco PVP...
if exist "src-tauri\target\release\better-roco-pvp.exe" (
    echo Launching Release native binary...
    start "" "src-tauri\target\release\better-roco-pvp.exe"
    goto :eof
)
netstat -ano | findstr ":1420 " | findstr "LISTENING" >nul 2>nul
if %errorlevel%==0 (
    if exist "src-tauri\target\debug\better-roco-pvp.exe" (
        echo Vite dev server detected on port 1420, launching native desktop window...
        start "" "src-tauri\target\debug\better-roco-pvp.exe"
        goto :eof
    )
)
call npm run tauri dev
if errorlevel 1 (
    echo.
    echo Launch failed with errorlevel %errorlevel%.
    pause
)
