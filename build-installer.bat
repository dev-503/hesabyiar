@echo off
chcp 65001 >nul
setlocal EnableExtensions
title Hesabyar - build installer
cd /d "%~dp0"

where cargo >nul 2>nul
if errorlevel 1 (
    echo [x] Rust نصب نیست. ابتدا install.bat را اجرا کنید.
    pause
    exit /b 1
)
cargo tauri --version >nul 2>nul
if errorlevel 1 (
    echo [x] tauri-cli نصب نیست. ابتدا install.bat را اجرا کنید.
    pause
    exit /b 1
)
if not exist "src-tauri\tauri.conf.json" (
    echo [x] پوشه‌ی src-tauri یا فایل tauri.conf.json پیدا نشد.
    pause
    exit /b 1
)

echo ==================================================
echo    ساخت نصب‌کننده‌ی ویندوز - NSIS
echo ==================================================
echo.
echo [..] cargo tauri build
echo      بار اول ممکن است ۵ تا ۱۰ دقیقه طول بکشد.
echo.
call cargo tauri build
if errorlevel 1 (
    echo.
    echo [x] ساخت ناموفق بود. متن خطای بالا را ببینید.
    pause
    exit /b 1
)

set "SETUP="
for %%f in ("src-tauri\target\release\bundle\nsis\*-setup.exe") do set "SETUP=%%~ff"
if not defined SETUP (
    echo.
    echo [!] فایل نصب‌کننده ساخته نشد.
    echo     خروجی exe همچنان در src-tauri\target\release موجود است.
    pause
    exit /b 1
)

if not exist "dist" mkdir "dist"
copy /y "%SETUP%" "dist\Hesabyar-Setup.exe" >nul
if errorlevel 1 (
    echo [x] کپی فایل نصب‌کننده ناموفق بود.
    pause
    exit /b 1
)

echo.
echo [ok] نصب‌کننده آماده است: dist\Hesabyar-Setup.exe
for %%f in ("dist\Hesabyar-Setup.exe") do echo      حجم: %%~zf بایت
echo.
echo      این نصب‌کننده پنجره‌ی بومی WebView2 دارد و به مرورگر نیاز ندارد.
pause
exit /b 0
