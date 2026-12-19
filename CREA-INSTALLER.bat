@echo off
title Drum Chopper - compila
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
where cargo >nul 2>nul
if errorlevel 1 (
  echo.
  echo  Rust non e' installato. Installa "Rustup" e "Visual Studio Build Tools" ^(C++^) e riprova.
  echo.
  pause
  exit /b 1
)
if not exist "node_modules\@tauri-apps\cli" call npm install --no-fund --no-audit
echo  Compilo Drum Chopper... (la prima volta qualche minuto, poi molto meno)
call npx tauri build
if errorlevel 1 (
  echo.
  echo  Qualcosa e' andato storto durante la compilazione.
  pause
  exit /b 1
)
copy /y "src-tauri\target\release\drum-chopper.exe" "Drum Chopper.exe" >nul
if not exist dist mkdir dist
copy /y "src-tauri\target\release\bundle\nsis\*.exe" dist\ >nul
echo.
echo  Fatto!
echo   - "Drum Chopper.exe"  qui nella cartella: si apre con doppio clic, non va installato
echo   - cartella "dist": installer con collegamento sul desktop
if /i not "%~1"=="silent" (
  start "" "%~dp0dist"
  pause
)
