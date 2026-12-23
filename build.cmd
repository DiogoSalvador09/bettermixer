@echo off
rem Builds everything into build\. "build log" makes an add-on that tests itself and writes a log.
rem "build zip" also packs build\bettermixer-windows-x64.zip for a release, without this PC's folder names inside.
setlocal
cd /d "%~dp0"
set VSWHERE="%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist %VSWHERE% echo Visual Studio Build Tools with C++ are needed. & exit /b 1
for /f "usebackq delims=" %%i in (`%VSWHERE% -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set VS=%%i
if not defined VS echo Visual Studio Build Tools with C++ are needed. & exit /b 1
call "%VS%\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul || exit /b 1
if not exist build mkdir build
set F=/nologo /DNOMINMAX /std:c++20 /EHsc /O2 /MT /W3 /DUNICODE /D_UNICODE /D_CRT_SECURE_NO_WARNINGS /Fobuild\
if "%1"=="log" set F=%F% /DBETTERMIXER_LOG
cl %F% addon\scale_test.cpp /Fe:build\scale_test.exe || exit /b 1
build\scale_test.exe || exit /b 1
cl %F% /LD addon\addon.cpp /Fe:build\bettermixer_addon.dll /link /DEF:addon\addon.def windowsapp.lib ole32.lib oleaut32.lib || exit /b 1
rem The shell runs in an app container, which needs read access to the DLL.
icacls build\bettermixer_addon.dll /grant *S-1-15-2-1:(RX) *S-1-15-2-2:(RX) >nul || exit /b 1
if "%1"=="zip" set "RUSTFLAGS=-Ctarget-feature=+crt-static --remap-path-prefix=%USERPROFILE%=home"
cargo build --release || exit /b 1
copy /y target\release\bettermixer.exe build\ >nul || exit /b 1
copy /y target\release\testtone.exe build\ >nul || exit /b 1
if "%1"=="zip" powershell -NoProfile -Command "Compress-Archive -Force build\bettermixer.exe,build\bettermixer_addon.dll,LICENSE build\bettermixer-windows-x64.zip" || exit /b 1
echo Done. Run build\bettermixer.exe
