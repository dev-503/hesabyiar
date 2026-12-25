@echo off
chcp 65001 >nul
setlocal EnableExtensions
cd /d "%~dp0.."

call "%~dp0vsenv.bat"
if errorlevel 1 (
    pause
    exit /b 1
)

call cargo build --release
if errorlevel 1 (
    echo [x] بیلد ناموفق بود.
    pause
    exit /b 1
)

if not exist "dist" mkdir "dist"
copy /y "target\release\hesabyar.exe" "dist\Hesabyar.exe" >nul
if errorlevel 1 (
    echo [x] کپی فایل اجرایی به dist\Hesabyar.exe ناموفق بود.
    pause
    exit /b 1
)

echo [ok] فایل اجرایی آماده است: dist\Hesabyar.exe
