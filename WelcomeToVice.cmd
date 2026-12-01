@echo off
rem Opens the launcher; makes WelcomeToVice.exe the first time (it needs Rust and the MSVC build tools).
cd /d "%~dp0"
if exist WelcomeToVice.exe goto abrir
where cargo >nul 2>nul || set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
where cargo >nul 2>nul || goto sem_rust
echo Gerando o launcher (uma vez, menos de um minuto)...
cargo build --release --locked --manifest-path launcher\Cargo.toml --target-dir target\launcher || goto falhou
copy /y target\launcher\release\WelcomeToVice.exe . >nul || goto falhou
:abrir
start "" "%~dp0WelcomeToVice.exe"
exit /b 0
:sem_rust
echo O Rust nao esta instalado. Instale com:
echo   winget install --id Rustlang.Rustup -e
echo e as ferramentas C++ com:
echo   winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
echo Depois abra este arquivo de novo.
pause
exit /b 1
:falhou
echo Nao deu para gerar o launcher; a causa esta nas linhas acima.
pause
exit /b 1
