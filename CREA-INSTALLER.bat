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
echo  Compilo Drum Chopper... (la prima volta qualche minuto, poi molto meno)
cargo build --release
if errorlevel 1 (
  echo.
  echo  Qualcosa e' andato storto durante la compilazione.
  pause
  exit /b 1
)
copy /y "target\release\drum-chopper.exe" "Drum Chopper.exe" >nul

rem --- installer (NSIS) con cargo-packager: la prima volta viene installato da solo ---
where cargo-packager >nul 2>nul
if errorlevel 1 (
  echo  Installo cargo-packager, serve per creare l'installer ^(solo la prima volta^)...
  cargo install cargo-packager --locked
)
if not exist dist mkdir dist
cargo packager --release --formats nsis
if errorlevel 1 (
  echo.
  echo  "Drum Chopper.exe" e' pronto, ma non sono riuscito a creare l'installer.
  if /i not "%~1"=="silent" pause
  exit /b 0
)
echo.
echo  Fatto!
echo   - "Drum Chopper.exe"  qui nella cartella: si apre con doppio clic, non va installato
echo   - cartella "dist": installer con collegamento sul desktop
if /i not "%~1"=="silent" (
  start "" "%~dp0dist"
  pause
)
