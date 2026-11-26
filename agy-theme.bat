@echo off
setlocal
set "SCRIPT_DIR=%~dp0"
if exist "%SCRIPT_DIR%target\release\agent-theme.exe" (
    "%SCRIPT_DIR%target\release\agent-theme.exe" --install %*
) else (
    agent-theme.exe --install %*
)
