@echo off
cd /d "%~dp0"
if not exist "Drum Chopper.exe" call "%~dp0CREA-INSTALLER.bat" silent
if exist "Drum Chopper.exe" start "" "%~dp0Drum Chopper.exe"
