@echo off
chcp 65001 >nul
setlocal EnableExtensions
title Hesabyar - run
cd /d "%~dp0"

rem اگر ساخته نشده، اول بساز
if not exist "dist\Hesabyar.exe" (
    echo [..] خروجی پیدا نشد - ساخت نسخه‌ی قابل‌حمل...
    call build.bat
    if not exist "dist\Hesabyar.exe" (
        echo [x] ساخت انجام نشد.
        pause
        exit /b 1
    )
)

echo [..] اجرای حساب‌یار...
start "" "dist\Hesabyar.exe"
exit /b 0
