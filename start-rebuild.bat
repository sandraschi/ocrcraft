@echo off
REM Close any running OCRCraft window, rebuild from source, and launch.
taskkill /F /IM ocrcraft-app.exe >nul 2>&1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0start.ps1" -ForceBuild %*
if errorlevel 1 (
  echo.
  echo [%~n0] exited with error %errorlevel% - window held open
  pause
  exit /b 1
)
exit /b 0
