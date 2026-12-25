@echo off
chcp 65001 >nul
setlocal EnableExtensions
title Hesabyar - build portable exe
cd /d "%~dp0"

where cargo >nul 2>nul
if errorlevel 1 (
    echo [x] Rust نصب نیست. ابتدا install.bat را اجرا کنید.
    pause
    exit /b 1
)

echo ==================================================
echo    ساخت نسخه‌ی قابل‌حمل - یک فایل exe بدون نصب
echo ==================================================
echo.
echo [..] cargo build --release
echo      بار اول چند دقیقه طول می‌کشد.
echo.
call cargo build --release
if errorlevel 1 (
    echo.
    echo [x] ساخت ناموفق بود. متن خطای بالا را ببینید.
    pause
    exit /b 1
)

if not exist "dist" mkdir "dist"
copy /y "target\release\hesabyar.exe" "dist\Hesabyar.exe" >nul
if errorlevel 1 (
    echo [x] کپی فایل خروجی ناموفق بود.
    pause
    exit /b 1
)

echo.
echo [ok] آماده است: dist\Hesabyar.exe
for %%f in ("dist\Hesabyar.exe") do echo      حجم: %%~zf بایت
echo.
echo      با اجرای این فایل، رابط کاربری در پنجره‌ی Edge یا Chrome باز می‌شود.
pause
exit /b 0
