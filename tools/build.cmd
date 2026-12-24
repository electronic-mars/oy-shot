@echo off
rem The program and its installer: dist\OYShot-X.Y.Z-setup.exe. Needs Rust, the Windows SDK and Inno Setup 6.
setlocal
cd /d "%~dp0.."
rem the package's own version is the first in the file, those of the crates come after it
set VERSION=
for /f "tokens=3 delims= " %%v in ('findstr /b /c:"version = " Cargo.toml') do if not defined VERSION set VERSION=%%~v
cargo build --release || exit /b 1
set ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe
if not exist "%ISCC%" set ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe
"%ISCC%" /Qp /DAppVersion=%VERSION% "/DExe=..\target\release\OYShot.exe" "/DOut=..\dist" tools\installer.iss || exit /b 1
copy /y target\release\OYShot.exe dist\ >nul
echo dist\OYShot-%VERSION%-setup.exe
