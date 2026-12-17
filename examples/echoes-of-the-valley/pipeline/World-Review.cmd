@echo off
setlocal
"%~dp0valley-review.exe" gui --assets "%~dp0game" %*
set "review_exit=%errorlevel%"
if not "%review_exit%"=="0" pause
exit /b %review_exit%
