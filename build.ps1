$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
function Run([string]$cmd, [string[]]$arguments) {
    & $cmd @arguments
    if ($LASTEXITCODE -ne 0) { throw "$cmd terminó con código $LASTEXITCODE" }
}
foreach ($cmd in @('cargo','rustc','node','npm.cmd')) { Get-Command $cmd -ErrorAction Stop | Out-Null }
Write-Host '[10%] Dependencias'
if (Test-Path package-lock.json) { Run 'npm.cmd' @('ci') } else { Run 'npm.cmd' @('install') }
if (!(Test-Path Cargo.lock)) { Run 'cargo' @('generate-lockfile') }
Write-Host '[35%] Pruebas'
Run 'npm.cmd' @('run','typecheck')
Run 'cargo' @('test','--locked','-p','aegis-core')
Write-Host '[60%] Compilación NSIS'
Run 'npm.cmd' @('run','tauri','--','build','--bundles','nsis')
Write-Host '[100%] Instalador en target/release/bundle/nsis/'
