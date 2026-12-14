$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$started = Get-Date
$os = [System.Runtime.InteropServices.RuntimeInformation]::OSDescription
$arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
function Log([string]$Message) { Write-Host "[$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz')] $Message" }
function Run([string]$Command, [string[]]$Arguments) {
    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Command failed status=$LASTEXITCODE args=$($Arguments -join ' ')" }
}
try {
    if ($env:OS -ne 'Windows_NT') { throw "Native Windows builds require Windows; host=$os. Windows cross-builds are unsupported." }
    if ($arch -notin @('x64','arm64')) { throw "Unsupported native Windows architecture: $arch" }
    foreach ($cmd in @('cargo','rustc','node','npm.cmd')) { Get-Command $cmd -ErrorAction Stop | Out-Null }
    $version = (Get-Content package.json -Raw | ConvertFrom-Json).version
    Log "AegisLab $version start os=$os arch=$arch node=$(node --version) npm=$(npm.cmd --version) rustc=$(rustc --version) cargo=$(cargo --version)"
    if (!(Test-Path package-lock.json)) { throw 'package-lock.json missing; refusing unlocked dependency install.' }
    Run 'npm.cmd' @('ci')
    Run 'npm.cmd' @('run','typecheck')
    Run 'cargo' @('test','--locked','-p','aegis-core')
    Log 'Building native NSIS and MSI bundles'
    Run 'npm.cmd' @('run','tauri','--','build','--bundles','nsis,msi')
    $source = Join-Path $PSScriptRoot 'target/release/bundle'
    $out = Join-Path $PSScriptRoot "release/windows/$arch"
    New-Item -ItemType Directory -Force -Path $out | Out-Null
    foreach ($kind in @('nsis','msi')) {
        $dir = Join-Path $source $kind
        $files = @(Get-ChildItem -LiteralPath $dir -File -ErrorAction SilentlyContinue)
        if ($files.Count -eq 0) { throw "Expected $kind artifact missing from $dir" }
        foreach ($file in $files) { Copy-Item -LiteralPath $file.FullName -Destination $out -Force }
    }
    $exe = Join-Path $PSScriptRoot 'target/release/AegisLab.exe'
    if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw "Native executable missing: $exe" }
    $licenses = Join-Path $PSScriptRoot 'release/licenses'
    New-Item -ItemType Directory -Force -Path $licenses | Out-Null
    $licenseSource = Join-Path $licenses "THIRD-PARTY-NOTICES-windows-$arch.txt"
    $licenseDistribution = Join-Path $out 'THIRD-PARTY-NOTICES.txt'
    foreach ($knownFile in @($licenseSource, $licenseDistribution)) {
        if (Test-Path -LiteralPath $knownFile) {
            $item = Get-Item -LiteralPath $knownFile -Force
            if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw "Refusing to replace non-regular or reparse-point notice path: $knownFile"
            }
        }
    }
    Run 'node' @('scripts/collect-licenses.mjs','--out',$licenseSource)
    Copy-Item -LiteralPath $licenseSource -Destination $licenseDistribution -Force
    $portable = Join-Path $out '.portable-stage'
    if (Test-Path -LiteralPath $portable) {
        $item = Get-Item -LiteralPath $portable -Force
        if (!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Refusing to replace unsafe portable staging path: $portable"
        }
        Remove-Item -LiteralPath $portable -Recurse -Force
    }
    New-Item -ItemType Directory -Path $portable | Out-Null
    Copy-Item -LiteralPath $exe -Destination (Join-Path $portable 'AegisLab.exe')
    Copy-Item -LiteralPath $licenseDistribution -Destination (Join-Path $portable 'THIRD-PARTY-NOTICES.txt')
    Set-Content -LiteralPath (Join-Path $portable 'PORTABLE-WINDOWS.txt') -Encoding utf8 -Value @(
        'Portable package contains only AegisLab.exe; it is not a self-contained installation.'
        'Microsoft Edge WebView2 Runtime must be installed on the target Windows system.'
        'No MSI is included in this portable ZIP.'
    )
    $zip = Join-Path $out "AegisLab-$version-windows-$arch-portable.zip"
    Compress-Archive -Path (Join-Path $portable '*') -DestinationPath $zip -Force
    Remove-Item -LiteralPath $portable -Recurse -Force
    Run 'node' @('scripts/verify-artifacts.mjs','--write',$out)
    Run 'node' @('scripts/verify-artifacts.mjs','--verify',$out)
    Get-ChildItem -LiteralPath $out -File | ForEach-Object { Log "Artifact $($_.FullName) size=$($_.Length)" }
    Log "SUCCESS status=0 elapsed=$([int]((Get-Date)-$started).TotalSeconds)s final=$out"
} catch {
    Log "ERROR status=1 os=$os arch=$arch elapsed=$([int]((Get-Date)-$started).TotalSeconds)s artifact_paths=release/windows/$arch message=$($_.Exception.Message)"
    exit 1
}
