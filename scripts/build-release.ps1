<#
.SYNOPSIS
Builds and packages the Windows x64 release (koelsch.exe, koelsch-launcher.exe and NSIS setup).
.DESCRIPTION
Both programs are built from the current checkout with a fresh build ID (commit + time) that is
compiled into them (apps/larp/build.rs, launcher/src-tauri/build.rs). Before and after zipping,
the script checks that both executables carry that ID, so an executable left over from an
earlier build or another target folder can never be packaged (v0.4.14 shipped a stale
koelsch.exe that way). The launcher and its NSIS setup are built with the Tauri CLI through
pnpm. The script also refuses a checkout with uncommitted changes and versions that disagree
between the launcher manifests and CHANGELOG.md.
.PARAMETER TargetDir
Cargo output directory. Defaults to CARGO_TARGET_DIR, then the checkout's target directory.
The launcher is built into <TargetDir>\launcher.
.PARAMETER SkipBuild
Packages existing builds. Both must carry a build ID of the current commit, from the same run
of this script. The NSIS setup is rebuilt from the existing launcher and staged payload.
.PARAMETER SkipInstaller
Builds only portable packages and removes any previous installer from dist.
.PARAMETER WithLinux
Also package koelsch-linux-x86_64.tar.gz for Wine or Proton using Python 3.10+ on PATH.
Omitting this switch removes any previous Linux archive from dist.
.PARAMETER LinuxLauncher
Path to the native x86-64 Tauri launcher from a trusted Linux build of this commit.
.PARAMETER LinuxLauncherSha256
SHA-256 supplied by that build, verified before and after packing.
.PARAMETER BuildId
Shared <commit12>-<yyyyMMddHHmmss> identity. Required for a fresh -WithLinux build.
With -SkipBuild the staged Windows executables provide the identity.
.PARAMETER AllowDirty
Packages a checkout with uncommitted changes, including untracked files (test builds only).
.EXAMPLE
.\scripts\build-release.ps1 -TargetDir F:\DevCaches\vodka-fat
#>
[CmdletBinding()]
param(
    [string]$TargetDir = $env:CARGO_TARGET_DIR,
    [switch]$SkipBuild,
    [switch]$SkipInstaller,
    [switch]$WithLinux,
    [string]$LinuxLauncher,
    [string]$LinuxLauncherSha256,
    [string]$BuildId,
    [switch]$AllowDirty,
    [switch]$Help
)

$ErrorActionPreference = 'Stop'
if ($Help) {
    Get-Help $PSCommandPath -Detailed
    return
}

# PowerShell 7 binds a $null argument to an empty string, so SetEnvironmentVariable
# would leave a variable set to "" instead of removing it. Cargo rejects an empty
# CARGO_PROFILE_RELEASE_CODEGEN_UNITS, so remove the variable explicitly.
function Set-ProcessEnvironmentVariable([string]$Name, $Value) {
    if ($null -eq $Value) {
        Remove-Item -LiteralPath "Env:$Name" -ErrorAction SilentlyContinue
    } else {
        [Environment]::SetEnvironmentVariable($Name, [string]$Value, 'Process')
    }
}

function Find-Dxc {
    if ($env:DXC) {
        $command = Get-Command -Name $env:DXC -CommandType Application -ErrorAction SilentlyContinue |
            Select-Object -First 1
        if (-not $command) { throw "DXC points to '$env:DXC', which could not be found." }
        return $command.Source
    }

    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    foreach ($root in @($kits, 'C:\VulkanSDK')) {
        $relativeDxc = if ($root -eq $kits) { 'x64\dxc.exe' } else { 'Bin\dxc.exe' }
        $versions = Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue |
            Where-Object Name -Match '^\d+\.\d+(\.\d+){0,2}$' |
            Sort-Object { [version]$_.Name } -Descending
        foreach ($version in $versions) {
            $candidate = Join-Path $version.FullName $relativeDxc
            if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
        }
    }

    $command = Get-Command -Name dxc.exe -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($command) { return $command.Source }
    throw 'DXC could not be found. Install the Windows or Vulkan SDK, or set DXC to dxc.exe.'
}

# Finds pnpm or corepack's pnpm shim and verifies that it starts.
function Resolve-Pnpm {
    $command = @(if (Get-Command pnpm -ErrorAction SilentlyContinue) {
        'pnpm'
    } elseif (Get-Command corepack -ErrorAction SilentlyContinue) {
        'corepack', 'pnpm'
    } else {
        throw "pnpm not found on PATH, and corepack is unavailable. Install pnpm or run 'corepack enable' before building a release."
    })
    $exe = $command[0]
    $prefix = @($command | Select-Object -Skip 1)
    # Judge by the exit code alone: corepack's pnpm writes a download notice to stderr on first use.
    $preference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $exe @prefix --version | Out-Null
    } finally {
        $ErrorActionPreference = $preference
    }
    if ($LASTEXITCODE -ne 0) { throw "pnpm failed to start ('$($command -join ' ') --version')." }
    [pscustomobject]@{ Exe = $exe; Prefix = $prefix }
}

# The build IDs (`VODKA-BUILD-ID:<commit12>-<yyyyMMddHHmmss>;`) found in an executable's bytes.
function Get-BuildIds([byte[]]$Bytes) {
    $text = [Text.Encoding]::GetEncoding(28591).GetString($Bytes)
    @([regex]::Matches($text, 'VODKA-BUILD-ID:([0-9a-f]{12}-\d{14});') | ForEach-Object { $_.Groups[1].Value } |
        Select-Object -Unique)
}

# Throws unless the executable carries exactly the expected build ID.
function Assert-BuildId([string]$Name, [byte[]]$Bytes, [string]$Expected) {
    $ids = @(Get-BuildIds $Bytes)
    if ($ids.Count -ne 1 -or $ids[0] -ne $Expected) {
        $found = if ($ids.Count) { $ids -join ', ' } else { 'none (a build made outside this script)' }
        throw "$Name has build ID $found, expected $Expected. Refusing to package a stale or foreign build."
    }
}

# Read only the launcher's [package] or [[package]] table, never a dependency's version.
function Get-LauncherVersion([string]$Path) {
    $packages = @((Get-Content -LiteralPath $Path -Raw) -csplit '(?m)^(?=\[)' |
        Where-Object { $_ -cmatch '^(?:\[package\]|\[\[package\]\])\s' -and $_ -cmatch '(?m)^name\s*=\s*"larp-launcher"\s*$' })
    if ($packages.Count -ne 1 -or $packages[0] -cnotmatch '(?m)^version\s*=\s*"([^"]+)"\s*$') {
        throw "Expected one larp-launcher package with a version in '$Path'."
    }
    $Matches[1]
}

# Runs a native command in a folder with extra environment variables, restoring them after.
function Invoke-Build([string]$Dir, [hashtable]$Env, [scriptblock]$Command) {
    $previous = @{}
    Push-Location -LiteralPath $Dir
    try {
        foreach ($name in $Env.Keys) {
            $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
            Set-ProcessEnvironmentVariable $name $Env[$name]
        }
        # Windows PowerShell turns redirected cargo and pnpm progress on
        # stderr into error records. Judge the native command by its exit code.
        $ErrorActionPreference = 'Continue'
        & $Command
        if ($LASTEXITCODE -ne 0) { throw "Build step in '$Dir' failed with exit code $LASTEXITCODE." }
    } finally {
        Pop-Location
        foreach ($name in $previous.Keys) {
            Set-ProcessEnvironmentVariable $name $previous[$name]
        }
    }
}

$repo = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
if (-not $TargetDir) { $TargetDir = Join-Path $repo 'target' }
$TargetDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetDir)
$launcherTargetDir = Join-Path $TargetDir 'launcher'
$targetTriple = 'x86_64-pc-windows-msvc'
$launcherDir = Join-Path $repo 'launcher'

# The commit being released, and a clean checkout so the build matches it.
$commit = (& git -C $repo rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $commit -notmatch '^[0-9a-f]{40}$') { throw 'Could not read the checkout commit.' }
if (-not $AllowDirty) {
    $status = & git -C $repo status --porcelain=v1 --untracked-files=all
    if ($LASTEXITCODE -ne 0) { throw 'Could not check the checkout for uncommitted changes.' }
    # Only the seven untracked local icon drafts are exempt. Tracked changes still count.
    $dirty = $status | Where-Object { $_ -cnotmatch '^\?\? launcher/src-tauri/icons/icon-[1-7]\.png$' }
    if ($dirty) {
        throw "The checkout has uncommitted changes:`n$($dirty -join "`n")`nCommit them or pass -AllowDirty."
    }
}

# One version everywhere: the launcher reads its own to offer updates.
# Supports stable X.Y.Z and SemVer prereleases X.Y.Z-beta, X.Y.Z-beta.N,
# X.Y.Z-rc and X.Y.Z-rc.N (where CHANGELOG.md may already carry the base X.Y.Z
# section header).
$version = Get-LauncherVersion (Join-Path $launcherDir 'src-tauri\Cargo.toml')
$baseVersion = ($version -split '-', 2)[0]
$changelogVersion = ([regex]::Match((Get-Content -Raw -LiteralPath (Join-Path $repo 'CHANGELOG.md')), '(?m)^## (\d\S*)')).Groups[1].Value
$versions = [ordered]@{
    'launcher/src-tauri/Cargo.toml' = $version
    'launcher/src-tauri/Cargo.lock' = Get-LauncherVersion (Join-Path $launcherDir 'src-tauri\Cargo.lock')
    'launcher/src-tauri/tauri.conf.json' = (Get-Content -Raw -LiteralPath (Join-Path $launcherDir 'src-tauri\tauri.conf.json') | ConvertFrom-Json).version
    'launcher/package.json' = (Get-Content -Raw -LiteralPath (Join-Path $launcherDir 'package.json') | ConvertFrom-Json).version
}
$mismatches = @($versions.Values | Where-Object { $_ -isnot [string] -or $_ -cne $version })
$changelogOk = ($changelogVersion -ceq $version) -or ($version -cmatch '-(?:beta|rc)(?:\.\d+)?$' -and $changelogVersion -ceq $baseVersion)
if ($version -cnotmatch '^\d+\.\d+\.\d+(?:-(?:beta|rc)(?:\.\d+)?)?$' -or $mismatches.Count -or -not $changelogOk) {
    $versions['CHANGELOG.md'] = $changelogVersion
    throw "Versions disagree: $(($versions.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ', ')."
}

# Resolve the toolchain before the long build: missing pnpm or NSIS inputs should
# fail now, not after the fat-LTO link and shader pass.
if (-not $SkipInstaller) {
    foreach ($name in @('hooks.nsh', 'pin-taskbar.ps1')) {
        $path = Join-Path $launcherDir "src-tauri\windows\$name"
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            throw "Missing NSIS installer input '$path'."
        }
    }
}
$pnpm = if (-not $SkipBuild -or -not $SkipInstaller) { Resolve-Pnpm } else { $null }
$pnpmExe = if ($pnpm) { $pnpm.Exe } else { $null }
$pnpmPrefix = if ($pnpm) { @($pnpm.Prefix) } else { @() }
if ($pnpm) {
    Invoke-Build $launcherDir @{ COREPACK_ENABLE_AUTO_PIN = '0' } { & $pnpmExe @pnpmPrefix tauri --version }
}
if ($BuildId -and $BuildId -cnotmatch ('^' + $commit.Substring(0, 12) + '-[0-9]{14}$')) {
    throw 'BuildId must match the current commit and a 14-digit UTC timestamp.'
}
if ($WithLinux) {
    if (-not $LinuxLauncher -or $LinuxLauncherSha256 -notmatch '^[a-f0-9]{64}$') {
        throw 'Pass -LinuxLauncher and -LinuxLauncherSha256 from the trusted native build.'
    }
    if (-not $SkipBuild -and -not $BuildId) { throw 'Pass the matching Linux -BuildId.' }
    $LinuxLauncher = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($LinuxLauncher)
    if (-not (Test-Path -LiteralPath $LinuxLauncher -PathType Leaf)) {
        throw "Missing Linux Tauri launcher '$LinuxLauncher'. Build it with bash linux/build-native.sh."
    }
    $nativeFile = Get-Item -LiteralPath $LinuxLauncher -Force
    if ($nativeFile.PSIsContainer -or ($nativeFile.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Linux launcher must be a regular file.'
    }
    if ((Get-FileHash -LiteralPath $LinuxLauncher -Algorithm SHA256).Hash -ne $LinuxLauncherSha256) {
        throw 'Linux launcher SHA-256 mismatch.'
    }
    $python = Get-Command python -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $python) { throw 'Packaging with -WithLinux requires Python 3.10+ on PATH.' }
    & $python.Source -B -c 'import sys; sys.exit(sys.version_info < (3, 10))'
    if ($LASTEXITCODE -ne 0) { throw 'Packaging with -WithLinux requires Python 3.10+ on PATH.' }
    $linuxPackager = Join-Path $repo 'linux\package.py'
    if (-not (Test-Path -LiteralPath $linuxPackager -PathType Leaf)) {
        throw "Missing Linux packaging input '$linuxPackager'."
    }
}

$exe = Join-Path $TargetDir "$targetTriple\release\koelsch.exe"
$launcherReleaseDir = Join-Path $launcherTargetDir 'release'
$launcherCargoExe = Join-Path $launcherReleaseDir 'larp-launcher.exe'
$launcherExe = Join-Path $launcherReleaseDir 'koelsch-launcher.exe'
function Resolve-LauncherExe {
    $renamed = Join-Path $launcherReleaseDir 'koelsch-launcher.exe'
    if (Test-Path -LiteralPath $renamed -PathType Leaf) { return $renamed }
    $cargoName = Join-Path $launcherReleaseDir 'larp-launcher.exe'
    if (Test-Path -LiteralPath $cargoName -PathType Leaf) { return $cargoName }
    throw "Release executable missing at '$renamed'. Run the script without -SkipBuild first."
}

$simdFlags = '-C target-cpu=x86-64-v3 -C target-feature=+avx2,+fma,+bmi2'
if ($SkipBuild) {
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        throw "Release executable missing at '$exe'. Run the script without -SkipBuild first."
    }
    $stagedLauncher = Resolve-LauncherExe
    $ids = @(Get-BuildIds ([IO.File]::ReadAllBytes($exe)))
    if ($ids.Count -ne 1 -or -not $ids[0].StartsWith($commit.Substring(0, 12) + '-')) {
        throw "'$exe' was not built by this script from commit $($commit.Substring(0, 12)). Run without -SkipBuild."
    }
    if ($BuildId -and $BuildId -cne $ids[0]) { throw 'BuildId differs from the staged Windows build.' }
    $buildId = $ids[0]
    Assert-BuildId 'koelsch.exe' ([IO.File]::ReadAllBytes($exe)) $buildId
    Assert-BuildId 'koelsch-launcher.exe' ([IO.File]::ReadAllBytes($stagedLauncher)) $buildId
} else {
    if (-not $BuildId) {
        $buildId = $commit.Substring(0, 12) + '-' + (Get-Date).ToUniversalTime().ToString('yyyyMMddHHmmss')
    }
    $dxc = Find-Dxc
    & $dxc -help | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "DXC failed to start at '$dxc'." }

    # Fail on dependency or UI errors before spending minutes linking the runtime.
    Invoke-Build $launcherDir @{ COREPACK_ENABLE_AUTO_PIN = '0' } { & $pnpmExe @pnpmPrefix install --frozen-lockfile }
    Invoke-Build $launcherDir @{ COREPACK_ENABLE_AUTO_PIN = '0' } { & $pnpmExe @pnpmPrefix run build }

    # Both programs use x86-64-v3 (AVX2, FMA, BMI2). koelsch.exe also has fat
    # LTO and one codegen unit, as the published builds are.
    Invoke-Build $repo @{
        DXC = $dxc
        RUSTFLAGS = $simdFlags
        CARGO_ENCODED_RUSTFLAGS = $null
        CARGO_TARGET_DIR = $TargetDir
        CARGO_PROFILE_RELEASE_LTO = 'fat'
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '1'
        VODKA_BUILD_ID = $buildId
    } { cargo build --release --locked -p larp --features aftermath --target $targetTriple }
}

Assert-BuildId 'koelsch.exe' ([IO.File]::ReadAllBytes($exe)) $buildId

# build.rs writes shader output below the checkout, independent of CARGO_TARGET_DIR.
$shaderSource = Join-Path $repo 'shaders\replace'
$shaderOutput = Join-Path $repo 'target\shader-replace'
# Exclude shaders listed in RETIRED (crates/larp-gpu/src/retired_shaders.rs) so clean installs
# do not ship retired replacements or log "is retired" lines on boot (#227).
$shaderReplaceRs = Get-Content -Raw -LiteralPath (Join-Path $repo 'crates\larp-gpu\src\retired_shaders.rs')
# Fail closed if the Rust format changes, even if some entries still look valid.
$retiredBlocks = [regex]::Matches(($shaderReplaceRs -replace '(?m)//.*$', ''),
    '(?ms)^[ \t]*const RETIRED:\s*&\[&str\]\s*=\s*&\[(.*?)\];')
if ($retiredBlocks.Count -ne 1) { throw 'Expected one RETIRED shader list in retired_shaders.rs.' }
$retiredBlock = $retiredBlocks[0].Groups[1].Value.Trim() -replace ',$', ''
$retiredShaders = foreach ($entry in $retiredBlock.Split(',')) {
    if ($entry.Trim() -cnotmatch '^"([0-9a-f]{16}\.(?:compute|pixel|vertex|mesh))"$') {
        throw "Invalid or empty RETIRED shader entry in retired_shaders.rs: '$entry'."
    }
    $Matches[1]
}
$latestInclude = Get-ChildItem -LiteralPath (Join-Path $repo 'shaders') -File -Recurse |
    Where-Object Extension -In '.hlsli', '.h' |
    Sort-Object LastWriteTimeUtc -Descending |
    Select-Object -First 1
$sources = @(Get-ChildItem -LiteralPath $shaderSource -File |
    Where-Object Extension -In '.hlsl', '.views', '.interface', '.cbvs', '.srvs', '.tsrvs', '.tuavs' |
    Where-Object {
        $stem = [IO.Path]::GetFileNameWithoutExtension($_.Name).ToLowerInvariant()
        $retiredShaders -notcontains $stem
    })
if (-not ($sources | Where-Object Extension -EQ '.hlsl')) { throw 'No replacement shader sources found.' }

function Get-ShaderOutput([IO.FileInfo]$source, [string]$name) {
    $path = Join-Path $shaderOutput $name
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing shader output '$path'." }
    $output = Get-Item -LiteralPath $path
    if ($source.Extension -eq '.hlsl') {
        if ($output.Length -lt 32 -or $output.LastWriteTimeUtc -lt $source.LastWriteTimeUtc -or
            ($latestInclude -and $output.LastWriteTimeUtc -lt $latestInclude.LastWriteTimeUtc)) {
            throw "Shader output '$path' is incomplete or stale. Rebuild before packaging."
        }
    } elseif ((Get-FileHash -LiteralPath $path).Hash -ne (Get-FileHash -LiteralPath $source.FullName).Hash) {
        throw "Shader metadata '$path' differs from its source. Rebuild before packaging."
    }
    $output
}

# Only this compute shader has an unoptimized Blackwell variant. Keep the
# relative paths explicit so an old or unrelated output cannot enter the ZIP.
$shadowName = '191ecaed66eea3b1.compute.dxil'
$shaderFiles = [ordered]@{}
foreach ($source in $sources) {
    $name = if ($source.Extension -eq '.hlsl') {
        [IO.Path]::ChangeExtension($source.Name, '.dxil')
    } else {
        $source.Name
    }
    $shaderFiles[$name] = Get-ShaderOutput $source $name
    if ($name -eq $shadowName) {
        $odName = "nvidia-od/$shadowName"
        $od = Get-ShaderOutput $source $odName
        if ((Get-FileHash -LiteralPath $od.FullName).Hash -eq (Get-FileHash -LiteralPath $shaderFiles[$name].FullName).Hash) {
            throw "Blackwell shader '$odName' is identical to the optimized shader. Rebuild before packaging."
        }
        $shaderFiles[$odName] = $od
    }
}

# A fresh build must compile the shipped pack with the pinned release DXC.
# The launcher checks SHADER_PACK_SHA256 at startup and repairs the sidecars.
if (-not $SkipBuild) {
    $pcsetup = Join-Path $repo 'launcher\src-tauri\src\pcsetup.rs'
    $match = [regex]::Match((Get-Content -Raw -LiteralPath $pcsetup),
        'const SHADER_PACK_SHA256: &str = "([0-9a-f]{64})";')
    if (-not $match.Success) { throw 'Could not read SHADER_PACK_SHA256 from pcsetup.rs.' }
    $names = [string[]]@($shaderFiles.Keys)
    [Array]::Sort($names, [StringComparer]::Ordinal)
    $buffer = [IO.MemoryStream]::new()
    $hasher = [Security.Cryptography.SHA256]::Create()
    try {
        foreach ($name in $names) {
            $nameBytes = [Text.Encoding]::UTF8.GetBytes($name)
            $buffer.Write($nameBytes, 0, $nameBytes.Length)
            $buffer.WriteByte(0)
            $digest = $hasher.ComputeHash([IO.File]::ReadAllBytes($shaderFiles[$name].FullName))
            $buffer.Write($digest, 0, $digest.Length)
        }
        $digest = $hasher.ComputeHash($buffer.ToArray())
    } finally {
        $hasher.Dispose()
        $buffer.Dispose()
    }
    $fingerprint = ([BitConverter]::ToString($digest) -replace '-', '').ToLowerInvariant()
    if ($fingerprint -ne $match.Groups[1].Value) {
        throw "Shader pack fingerprint $fingerprint does not match SHADER_PACK_SHA256 $($match.Groups[1].Value). Use the pinned release DXC 1.9.2602.24."
    }
}

$package = 'koelsch-win64'
$zipName = "$package.zip"
$setupName = 'KOELSCH-Setup.exe'
$legacySetupName = 'KOELSCH-Setup.msi'
$linuxName = 'koelsch-linux-x86_64.tar.gz'
$dist = Join-Path $repo 'dist'
$symbols = Join-Path $dist 'symbols'
$release = Join-Path $dist $package
$stage = Join-Path $dist ('.release-' + [guid]::NewGuid().ToString('N') + '.part')
$payload = Join-Path $stage $package
$backup = Join-Path $stage 'previous'

$rootFiles = @('koelsch.exe', 'koelsch-launcher.exe', 'LICENSE', 'README.md', 'CHANGELOG.md')
$subfolders = @{
    'linux' = '^((setup|run|common)\.sh|README\.md)$'
    'scripts' = '^get-runtimes\.ps1$'
    'licenses' = '^(D3D12MA-(LICENSE|NOTICES)|VI-Ultrawide-CREDITS|unifrakturcook-OFL|Archivo-OFL)\.txt$'
    'shader-replace' = '^[0-9a-f]{16}\.(compute|pixel|vertex|mesh)\.(dxil|views|interface|cbvs|srvs|tsrvs|tuavs)$'
}
$copies = [ordered]@{
    'linux/run.sh' = 'linux\run.sh'
    'linux/setup.sh' = 'linux\setup.sh'
    'linux/common.sh' = 'linux\common.sh'
    'linux/README.md' = 'linux\README.md'
    'LICENSE' = 'LICENSE'
    'README.md' = 'README.md'
    'CHANGELOG.md' = 'CHANGELOG.md'
    'scripts/get-runtimes.ps1' = 'scripts\get-runtimes.ps1'
    'licenses/D3D12MA-LICENSE.txt' = 'crates\larp-gpu\d3d12ma\LICENSE.txt'
    'licenses/D3D12MA-NOTICES.txt' = 'crates\larp-gpu\d3d12ma\NOTICES.txt'
    'licenses/VI-Ultrawide-CREDITS.txt' = 'crates\larp-ultrawide\CREDITS.txt'
    'licenses/unifrakturcook-OFL.txt' = 'launcher\src\fonts\unifrakturcook-OFL.txt'
    'licenses/Archivo-OFL.txt' = 'crates\larp-overlay\assets\OFL.txt'
}

# A release folder where someone installed runtimes or copied personal data is in use.
if (Test-Path -LiteralPath $release) {
    $existing = Get-Item -LiteralPath $release -Force
    if (-not $existing.PSIsContainer -or $existing.FullName -ne $release -or
        ($existing.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Expected a normal release folder at '$release'."
    }
    foreach ($item in Get-ChildItem -LiteralPath $release -Force) {
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Move '$($item.FullName)' out of the release folder before rebuilding."
        }
        if ($item.PSIsContainer -and $subfolders.ContainsKey($item.Name)) {
            foreach ($file in Get-ChildItem -LiteralPath $item.FullName -Force) {
                if ($item.Name -eq 'shader-replace' -and $file.PSIsContainer -and $file.Name -eq 'nvidia-od' -and
                    -not ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                    foreach ($od in Get-ChildItem -LiteralPath $file.FullName -Force) {
                        if ($od.PSIsContainer -or ($od.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
                            $od.Name -ne $shadowName) {
                            throw "Move '$($od.FullName)' out of the release folder before rebuilding."
                        }
                    }
                    continue
                }
                if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
                    $file.Name -notmatch $subfolders[$item.Name]) {
                    throw "Move '$($file.FullName)' out of the release folder before rebuilding."
                }
            }
        } elseif ($item.PSIsContainer -or $item.Name -notin $rootFiles) {
            throw "Move '$($item.FullName)' out of the release folder before rebuilding."
        }
    }
}

$tauriTemp = $null
try {
    New-Item -ItemType Directory -Path $payload -Force | Out-Null
    foreach ($folder in $subfolders.Keys) {
        New-Item -ItemType Directory -Path (Join-Path $payload $folder) | Out-Null
    }
    Copy-Item -LiteralPath $exe -Destination (Join-Path $payload 'koelsch.exe')
    Copy-Item -LiteralPath $exe -Destination (Join-Path $stage 'koelsch.exe')
    foreach ($name in $copies.Keys) {
        Copy-Item -LiteralPath (Join-Path $repo $copies[$name]) -Destination (Join-Path $payload $name)
    }
    if ($shaderFiles.Contains("nvidia-od/$shadowName")) {
        New-Item -ItemType Directory -Path (Join-Path $payload 'shader-replace\nvidia-od') | Out-Null
    }
    foreach ($name in $shaderFiles.Keys) {
        Copy-Item -LiteralPath $shaderFiles[$name].FullName -Destination (Join-Path $payload "shader-replace/$name")
    }

    $launcherExe = $null
    if (-not ($SkipBuild -and $SkipInstaller)) {
        # Tauri builds the launcher, renames it to koelsch-launcher.exe, and creates
        # the NSIS setup. Keep the resource inputs and override config in a short
        # temporary path so long checkout paths never reach makensis.
        $tauriTemp = Join-Path ([IO.Path]::GetTempPath()) ('kns-' + [guid]::NewGuid().ToString('N').Substring(0, 12))
        New-Item -ItemType Directory -Path $tauriTemp -Force | Out-Null
        $buildOverride = [ordered]@{ beforeBuildCommand = '' }
        if ($SkipBuild -and -not $SkipInstaller) {
            # Build the app, but make the cargo step a successful no-op so the
            # existing launcher binary is bundled as-is.
            $buildOverride['runner'] = [ordered]@{ cmd = 'cmd.exe'; args = @('/d', '/c', 'echo', 'noop') }
        }
        $tauriOverride = [ordered]@{ build = $buildOverride }
        if (-not $SkipInstaller) {
            $resourceRoot = Join-Path $tauriTemp 'files'
            New-Item -ItemType Directory -Path $resourceRoot -Force | Out-Null
            $resources = [ordered]@{}
            foreach ($file in Get-ChildItem -LiteralPath $payload -Recurse -File) {
                $relative = $file.FullName.Substring($payload.Length + 1)
                $dest = Join-Path $resourceRoot $relative
                [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest))
                Copy-Item -LiteralPath $file.FullName -Destination $dest
                $resources[$dest] = $relative.Replace('\', '/')
            }
            $tauriOverride['bundle'] = [ordered]@{ targets = @('nsis'); resources = $resources }
        }
        $tauriConfig = Join-Path $tauriTemp 'tauri.conf.json'
        $tauriJson = $tauriOverride | ConvertTo-Json -Depth 6
        [IO.File]::WriteAllText($tauriConfig, $tauriJson + "`n", [Text.UTF8Encoding]::new($false))

        if ($SkipBuild -and -not $SkipInstaller) {
            # Tauri renames cargo's larp-launcher.exe to koelsch-launcher.exe.
            # Put the verified existing binary at cargo's expected name first.
            $currentLauncher = Resolve-LauncherExe
            if ($currentLauncher -ne $launcherCargoExe) {
                Copy-Item -LiteralPath $currentLauncher -Destination $launcherCargoExe -Force
            }
        }
        $tauriArgs = @('tauri', 'build', '--ci', '--no-binary-patching', '--config', $tauriConfig)
        if ($SkipInstaller) { $tauriArgs += '--no-bundle' } else { $tauriArgs += @('--bundles', 'nsis') }
        $tauriArgs += @('--', '--locked')
        Invoke-Build $launcherDir @{
            COREPACK_ENABLE_AUTO_PIN = '0'
            RUSTFLAGS = $simdFlags
            CARGO_ENCODED_RUSTFLAGS = $null
            CARGO_TARGET_DIR = $launcherTargetDir
            VODKA_BUILD_ID = $buildId
        } { & $pnpmExe @pnpmPrefix @tauriArgs }
        $launcherExe = Resolve-LauncherExe
    } else {
        $launcherExe = Resolve-LauncherExe
    }
    Assert-BuildId 'koelsch-launcher.exe' ([IO.File]::ReadAllBytes($launcherExe)) $buildId
    Copy-Item -LiteralPath $launcherExe -Destination (Join-Path $payload 'koelsch-launcher.exe')

    $setup = $null
    if (-not $SkipInstaller) {
        $nsisDir = Join-Path $launcherReleaseDir 'bundle\nsis'
        $nsisSetup = Join-Path $nsisDir "KOELSCH_${version}_x64-setup.exe"
        if (-not (Test-Path -LiteralPath $nsisSetup -PathType Leaf)) {
            $candidates = @(Get-ChildItem -LiteralPath $nsisDir -Filter '*setup.exe' -File -ErrorAction SilentlyContinue)
            if ($candidates.Count -ne 1) { throw "NSIS installer output not found at '$nsisSetup'." }
            $nsisSetup = $candidates[0].FullName
        }
        $setup = Join-Path $stage $setupName
        Copy-Item -LiteralPath $nsisSetup -Destination $setup
        if ((Get-Item -LiteralPath $setup).Length -lt 1MB) {
            throw "NSIS installer '$setup' is missing or unexpectedly small."
        }
    }

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = Join-Path $stage $zipName
    $entryNames = @('koelsch.exe', 'koelsch-launcher.exe') + @($copies.Keys) +
        @($shaderFiles.Keys | ForEach-Object { "shader-replace/$_" })
    $archive = [IO.Compression.ZipFile]::Open($zip, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($entryName in $entryNames) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, (Join-Path $payload $entryName), $entryName, [IO.Compression.CompressionLevel]::Optimal)
        }
    } finally {
        $archive.Dispose()
    }

    # Check what was zipped, not only what was built: every file present, both programs this build.
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $entries = @{}
        foreach ($entry in $archive.Entries) { $entries[$entry.FullName] = $entry }
        $missing = @($entryNames | Where-Object { -not $entries.ContainsKey($_) })
        if ($missing) { throw "The zip is missing: $($missing -join ', ')." }
        foreach ($name in @('koelsch.exe', 'koelsch-launcher.exe')) {
            $memory = New-Object IO.MemoryStream
            $stream = $entries[$name].Open()
            try { $stream.CopyTo($memory) } finally { $stream.Dispose() }
            Assert-BuildId "zipped $name" $memory.ToArray() $buildId
        }
    } finally {
        $archive.Dispose()
    }

    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
    $sumLines = New-Object System.Collections.Generic.List[string]
    $sumLines.Add("$hash  $zipName")
    $exeHash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $stage 'koelsch.exe')).Hash.ToLowerInvariant()
    $sumLines.Add("$exeHash  koelsch.exe")
    if ($setup) {
        $setupHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $setup).Hash.ToLowerInvariant()
        $sumLines.Add("$setupHash  $setupName")
    }

    if ($WithLinux) {
        $linuxArchive = Join-Path $stage $linuxName
        Invoke-Build $repo @{} {
            & $python.Source -B $linuxPackager $payload $linuxArchive --native $LinuxLauncher --sha256 $LinuxLauncherSha256 --commit $commit --version $version --build-id $buildId
        }
        if (-not (Test-Path -LiteralPath $linuxArchive -PathType Leaf) -or (Get-Item -LiteralPath $linuxArchive).Length -eq 0) {
            throw "Linux archive '$linuxArchive' is missing or empty."
        }
        $linuxHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $linuxArchive).Hash.ToLowerInvariant()
        $sumLines.Add("$linuxHash  $linuxName")
    }
    $sums = Join-Path $stage 'SHA256SUMS.txt'
    [IO.File]::WriteAllText($sums, ($sumLines -join "`n") + "`n", [Text.Encoding]::ASCII)

    # Crash diagnostics use the external PDBs; keep them beside the release files
    # and out of the shipped zip. Older toolchains may not emit one.
    if (-not $SkipBuild -and (Test-Path -LiteralPath $symbols)) {
        Remove-Item -LiteralPath $symbols -Recurse -Force
    }
    foreach ($pdb in @(
        (Join-Path $TargetDir "$targetTriple\release\koelsch.pdb"),
        (Join-Path $launcherReleaseDir 'larp-launcher.pdb'),
        (Join-Path $launcherReleaseDir 'koelsch-launcher.pdb')
    )) {
        if (Test-Path -LiteralPath $pdb -PathType Leaf) {
            [void][IO.Directory]::CreateDirectory($symbols)
            Copy-Item -LiteralPath $pdb -Destination (Join-Path $symbols (Split-Path -Leaf $pdb)) -Force
        }
    }

    if (Test-Path -LiteralPath $release) { [IO.Directory]::Move($release, $backup) }
    try {
        # A locked old installer must stop the release before the new folder or
        # zip appears. File.Delete is a no-op when neither exists. Also remove
        # any stale MSI from older releases.
        [IO.File]::Delete((Join-Path $dist $setupName))
        [IO.File]::Delete((Join-Path $dist $legacySetupName))
        if (-not $WithLinux) { [IO.File]::Delete((Join-Path $dist $linuxName)) }
        [IO.Directory]::Move($payload, $release)
    } catch {
        if (Test-Path -LiteralPath $backup) { [IO.Directory]::Move($backup, $release) }
        throw
    }
    Move-Item -LiteralPath $zip -Destination (Join-Path $dist $zipName) -Force
    Move-Item -LiteralPath (Join-Path $stage 'koelsch.exe') -Destination (Join-Path $dist 'koelsch.exe') -Force
    if ($setup) {
        Move-Item -LiteralPath $setup -Destination (Join-Path $dist $setupName) -Force
    }
    if ($WithLinux) {
        Move-Item -LiteralPath $linuxArchive -Destination (Join-Path $dist $linuxName) -Force
    }
    Move-Item -LiteralPath $sums -Destination (Join-Path $dist 'SHA256SUMS.txt') -Force
} finally {
    if ($tauriTemp -and (Test-Path -LiteralPath $tauriTemp -PathType Container)) {
        $resolvedTemp = (Resolve-Path -LiteralPath $tauriTemp).ProviderPath
        if ((Split-Path -Leaf $resolvedTemp) -like 'kns-*' -and
            $resolvedTemp.StartsWith([IO.Path]::GetTempPath(), [StringComparison]::OrdinalIgnoreCase)) {
            Remove-Item -LiteralPath $resolvedTemp -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
    $preserveBackup = (Test-Path -LiteralPath $backup) -and -not (Test-Path -LiteralPath $release)
    if ($preserveBackup) {
        Write-Warning "The previous release folder is still at '$backup'."
    } elseif (Test-Path -LiteralPath $stage -PathType Container) {
        $resolvedStage = (Resolve-Path -LiteralPath $stage).ProviderPath
        if ($resolvedStage -eq $stage -and $resolvedStage.StartsWith("$dist\", [StringComparison]::OrdinalIgnoreCase)) {
            Remove-Item -LiteralPath $resolvedStage -Recurse -Force
        }
    }
}

$installerNote = if ($setup) { ", $(Join-Path $dist $setupName)" } else { '' }
$linuxNote = if ($WithLinux) { ", $(Join-Path $dist $linuxName)" } else { '' }
Write-Host "Wrote $(Join-Path $dist $zipName)$installerNote$linuxNote and SHA256SUMS.txt: v$version, build $buildId ($($shaderFiles.Count) shader files)."
