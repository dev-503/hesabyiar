@echo off
chcp 65001 >nul
setlocal EnableExtensions
cd /d "%~dp0.."

call "%~dp0vsenv.bat"
if errorlevel 1 (
    pause
    exit /b 1
)

call cargo tauri build
if errorlevel 1 (
    echo [x] ساخت نصب‌کننده ناموفق بود.
    pause
    exit /b 1
)

set "SETUP="
for %%f in ("src-tauri\target\release\bundle\nsis\*-setup.exe") do set "SETUP=%%~ff"
if not defined SETUP (
    echo [x] فایل نصب‌کننده NSIS ساخته نشد.
    pause
    exit /b 1
)

if not exist "dist" mkdir "dist"
copy /y "%SETUP%" "dist\Hesabyar-Setup.exe" >nul
for %%f in ("%SETUP%") do copy /y "%SETUP%" "dist\%%~nxf" >nul
echo [ok] نصب‌کننده آماده است: dist\Hesabyar-Setup.exe
