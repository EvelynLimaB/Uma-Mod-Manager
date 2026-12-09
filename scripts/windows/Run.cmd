@echo off
rem Entry point for the package. Windows may refuse an unsigned executable before
rem it starts, and the only message is "Access is denied." This launcher turns that
rem silence into an explanation.

setlocal
set "HERE=%~dp0"

if not exist "%HERE%umml_ui.exe" (
    echo umml_ui.exe is missing from this folder.
    echo Unpack the whole zip, not a single file.
    pause
    exit /b 2
)

"%HERE%umml_ui.exe" %*
if errorlevel 1 (
    echo.
    echo Windows refused to start umml_ui.exe.
    echo.
    echo This build is not code-signed. Antivirus or a Windows policy can block it
    echo before it runs, and the only message is "Access is denied".
    echo.
    echo What to try, in order:
    echo   1. Right-click umml_ui.exe, Properties, Unblock, then run again.
    echo   2. Add an exclusion for this folder in Windows Security.
    echo   3. Build from source: see rust\README.md in the repository.
    echo.
    echo Details are in README.txt next to this file.
    pause
    exit /b 1
)
