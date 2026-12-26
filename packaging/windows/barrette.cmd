@echo off
rem What "barrette" is in a terminal. The program itself has no console, so a terminal does not
rem wait for it, and prints the next prompt over what it says.
if "%~1"=="" goto panel
"%~dp0..\barrette.exe" %*
exit /b
:panel
start "" "%~dp0..\barrette.exe"
