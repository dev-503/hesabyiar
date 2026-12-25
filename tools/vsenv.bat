@echo off
set "XWIN=C:\Users\Iran\.xwin"
set "LLVM=C:\Program Files\LLVM\bin"
if exist "%XWIN%\crt\lib\x64\libcmt.lib" if exist "%LLVM%\lld-link.exe" (
    set "PATH=%LLVM%;%PATH%"
    set "INCLUDE=%XWIN%\crt\include;%XWIN%\sdk\include\ucrt;%XWIN%\sdk\include\shared;%XWIN%\sdk\include\um;%XWIN%\sdk\include\winrt;%XWIN%\sdk\include\cppwinrt"
    set "LIB=%XWIN%\crt\lib\x64;%XWIN%\sdk\lib\ucrt\x64;%XWIN%\sdk\lib\um\x64"
    set "CC_x86_64_pc_windows_msvc=%LLVM%\clang-cl.exe"
    set "CXX_x86_64_pc_windows_msvc=%LLVM%\clang-cl.exe"
    set "AR_x86_64_pc_windows_msvc=%LLVM%\llvm-lib.exe"
    set "RC=%LLVM%\llvm-rc.exe"
    set "RC_x86_64_pc_windows_msvc=%LLVM%\llvm-rc.exe"
    set "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=%LLVM%\lld-link.exe"
    set "CFLAGS_x86_64_pc_windows_msvc=-MT -O2 -Wno-unused-command-line-argument"
    set "CXXFLAGS_x86_64_pc_windows_msvc=-MT -O2 -Wno-unused-command-line-argument"
    set "RUSTFLAGS=-C target-feature=+crt-static"
    echo [ok] Lightweight LLVM + xwin environment loaded
    exit /b 0
)
echo [x] LLVM + xwin not found
exit /b 1