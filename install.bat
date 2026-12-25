@echo off
chcp 65001 >nul
setlocal EnableExtensions EnableDelayedExpansion
title Hesabyar - install prerequisites
cd /d "%~dp0"

set "FAIL=0"

echo ==================================================
echo    حساب‌یار بازرگانی - آماده‌سازی محیط ساخت
echo ==================================================
echo.

rem ---------- 1) Rust ----------
where cargo >nul 2>nul
if errorlevel 1 (
    echo [x] Rust نصب نیست.
    echo     از https://rustup.rs فایل rustup-init.exe را نصب کنید و دوباره اجرا کنید.
    set "FAIL=1"
) else (
    for /f "delims=" %%v in ('cargo --version 2^>nul') do echo [ok] %%v
    for /f "delims=" %%t in ('rustc --version 2^>nul') do echo [ok] %%t
)

rem ---------- 2) WebView2 runtime ----------
set "WV2="
for /f "tokens=2,*" %%a in ('reg query "HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" /v pv 2^>nul ^| findstr /i "REG_SZ"') do set "WV2=%%b"
if not defined WV2 for /f "tokens=2,*" %%a in ('reg query "HKCU\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" /v pv 2^>nul ^| findstr /i "REG_SZ"') do set "WV2=%%b"
if defined WV2 (
    echo [ok] WebView2 runtime: !WV2!
) else (
    echo [!] WebView2 runtime پیدا نشد. نسخه‌ی دسکتاپ بدون آن اجرا نمی‌شود.
    echo     دانلود: https://developer.microsoft.com/microsoft-edge/webview2/
)

rem ---------- 4) tauri-cli ----------
cargo tauri --version >nul 2>nul
if errorlevel 1 (
    echo.
    echo [..] tauri-cli نصب نیست - برای ساخت نصب‌کننده لازم است.
    set "ANS="
    set /p "ANS=آیا همین حالا نصب شود؟ [Y/n] "
    if /i "!ANS!"=="n" (
        echo [!] رد شد. build.bat برای نسخه‌ی قابل‌حمل به tauri-cli نیازی ندارد.
    ) else (
        echo [..] cargo install tauri-cli --version ^2.12.4 --locked
        call cargo install tauri-cli --version ^2.12.4 --locked
        if errorlevel 1 (
            echo [x] نصب tauri-cli ناموفق بود. دستی اجرا کنید:  cargo install tauri-cli --locked
            set "FAIL=1"
        )
    )
) else (
    for /f "delims=" %%v in ('cargo tauri --version 2^>nul') do echo [ok] %%v
)

rem ---------- 5) پیش‌واکشی وابستگی‌ها ----------
echo.
echo [..] دانلود وابستگی‌های crate ها - بار اول ممکن است چند دقیقه طول بکشد
call cargo fetch
if errorlevel 1 (
    echo [x] دانلود وابستگی‌ها ناموفق بود - اتصال اینترنت را بررسی کنید.
    set "FAIL=1"
) else (
    echo [ok] وابستگی‌های هسته‌ی برنامه آماده است.
)
pushd src-tauri
call cargo fetch
if errorlevel 1 (
    echo [x] دانلود وابستگی‌های Tauri ناموفق بود.
    set "FAIL=1"
) else (
    echo [ok] وابستگی‌های Tauri آماده است.
)
popd

echo.
if "%FAIL%"=="1" (
    echo [!] برخی پیش‌نیازها کامل نیست - پیام‌های بالا را ببینید.
    echo     نسخه‌ی قابل‌حمل با build.bat همچنان قابل ساخت است.
) else (
    echo [ok] همه‌چیز آماده است.
    echo      build.bat            =^> dist\Hesabyar.exe
    echo      build-installer.bat  =^> dist\Hesabyar-Setup.exe
)
echo.
pause
exit /b %FAIL%
