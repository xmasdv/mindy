@echo off
rem Runs a command inside the MSVC x64 build environment (Windows dev helper).
rem Git Bash ships a coreutils `link` that shadows the MSVC linker; this
rem script puts the MSVC tools first on PATH.
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
%*
