@echo off
rem Builds everything into build\. "build log" makes an add-on that writes a log.
setlocal
cd /d "%~dp0"
call "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul || exit /b 1
if not exist build mkdir build
set F=/nologo /DNOMINMAX /std:c++20 /EHsc /O2 /MT /W3 /DUNICODE /D_UNICODE /D_CRT_SECURE_NO_WARNINGS /Fobuild\
if "%1"=="log" set F=%F% /DPAST100_LOG
cl %F% addon\scale_test.cpp /Fe:build\scale_test.exe || exit /b 1
build\scale_test.exe || exit /b 1
cl %F% /LD addon\addon.cpp /Fe:build\past100_addon.dll /link /DEF:addon\addon.def windowsapp.lib ole32.lib oleaut32.lib || exit /b 1
rem The shell runs in an app container, which needs read access to the DLL.
icacls build\past100_addon.dll /grant *S-1-15-2-1:(RX) *S-1-15-2-2:(RX) >nul || exit /b 1
