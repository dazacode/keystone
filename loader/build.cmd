@echo off
rem Builds keystone-loader.dll and the test mods into ..\out (MSVC x64).
setlocal
if defined VSCMD_VER goto build
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
for /f "usebackq delims=" %%i in (`call "%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VS=%%i"
call "%VS%\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 3
:build
set "ROOT=%~dp0.."
set "OUT=%ROOT%\out"
if not exist "%OUT%\obj" mkdir "%OUT%\obj"
cl /nologo /O2 /W4 /WX /MT /LD /Fo"%OUT%\obj\\" "%ROOT%\loader\keystone_loader.c" /Fe"%OUT%\keystone-loader.dll" /link /NOLOGO || exit /b 3
call :mod 1 good || exit /b 3
call :mod 2 crash-start || exit /b 3
call :mod 3 crash-later || exit /b 3
call :mod 4 fastfail || exit /b 3
lib /nologo /def:"%ROOT%\tests\mods\vicehook_imports.def" /machine:x64 /out:"%OUT%\obj\ViceHook.lib" >nul || exit /b 3
cl /nologo /O2 /W4 /MT /LD /Fo"%OUT%\obj\vicehook_test.obj" "%ROOT%\tests\mods\vicehook_test.c" /Fe"%OUT%\test-vicehook.asi" /link /NOLOGO "%OUT%\obj\ViceHook.lib" || exit /b 3
echo built: %OUT%
exit /b 0
:mod
cl /nologo /O2 /W4 /MT /LD /DTEST_KIND=%1 /Fo"%OUT%\obj\%2.obj" "%ROOT%\tests\mods\test_mods.c" /Fe"%OUT%\test-%2.dll" /link /NOLOGO
exit /b %errorlevel%
