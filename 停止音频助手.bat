@echo off
cd /d "%SystemRoot%"
taskkill /F /IM audio-source-helper.exe >nul 2>&1
exit /b 0
