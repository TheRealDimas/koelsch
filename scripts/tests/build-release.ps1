# Run with Windows PowerShell and Python 3.10+. No Cargo, DXC, pnpm or network required.
$ErrorActionPreference = 'Stop'
$temp = [IO.Path]::GetTempPath()
$fixture = Join-Path $temp ('koelsch-package-[local]-' + [guid]::NewGuid().ToString('N'))
$packager = Join-Path $fixture 'scripts\build-release.ps1'
$target = Join-Path $fixture 'target'
$fakeBin = Join-Path $fixture 'bin'
$fakeLog = Join-Path $temp ('koelsch-fake-pnpm-' + [guid]::NewGuid().ToString('N') + '.log')

function Set-FixtureFile([string]$Name, [string]$Content) {
    $path = Join-Path $fixture $Name
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path))
    [IO.File]::WriteAllText($path, $Content)
}

# No commits needed. Leave status to Git so the test exercises its real porcelain output.
function git {
    if ($args[2] -eq 'rev-parse') { return 'a' * 40 }
    & git.exe @args
}

function Assert-PackageFailure([string]$Pattern) {
    try {
        & $packager -TargetDir $target -SkipBuild -SkipInstaller
    } catch {
        if ($_.Exception.Message -notmatch $Pattern) { throw }
        return
    }
    throw "Expected packaging to fail with '$Pattern'."
}

try {
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $packager))
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\build-release.ps1') -Destination $packager
    foreach ($file in @('LICENSE', 'README.md', 'scripts/get-runtimes.ps1', 'crates/larp-ultrawide/CREDITS.txt',
        'crates/larp-gpu/d3d12ma/LICENSE.txt', 'crates/larp-gpu/d3d12ma/NOTICES.txt',
        'crates/larp-overlay/assets/OFL.txt', 'launcher/src/fonts/unifrakturcook-OFL.txt')) {
        Set-FixtureFile $file 'fixture'
    }
    $package = 'name = "larp-launcher"' + "`n" + 'version = "1.2.3"'
    $lock = 'launcher/src-tauri/Cargo.lock'
    Set-FixtureFile 'launcher/src-tauri/Cargo.toml' "[package]`n$package"
    Set-FixtureFile $lock "version = 4`n[[package]]`n$package"
    Set-FixtureFile 'launcher/package.json' '{"version":"1.2.3"}'
    Set-FixtureFile 'launcher/src-tauri/tauri.conf.json' '{"version":"1.2.3"}'
    Set-FixtureFile 'CHANGELOG.md' "## Unreleased`n## 1.2.3 - Example"
    $linux = @('linux/setup.sh', 'linux/run.sh', 'linux/common.sh', 'linux/README.md')
    foreach ($file in $linux) { Set-FixtureFile $file 'fixture' }
    Set-FixtureFile 'linux/build.sh' 'source only'
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\..\linux\package.py') -Destination (Join-Path $fixture 'linux\package.py')
    $rust = 'crates/larp-gpu/src/retired_shaders.rs'
    $list = 'const RETIRED: &[&str] = &['
    Set-FixtureFile $rust ($list + " // ignored`n" + '"aaaaaaaaaaaaaaaa.pixel",];')
    $shadow = '191ecaed66eea3b1.compute'
    $odName = "shader-replace/nvidia-od/$shadow.dxil"
    foreach ($shader in 'aaaaaaaaaaaaaaaa.pixel', 'bbbbbbbbbbbbbbbb.compute', $shadow) {
        Set-FixtureFile "shaders/replace/$shader.hlsl" 'fixture'
        Set-FixtureFile "target/shader-replace/$shader.dxil" ('0' * 32)
    }
    $sidecars = foreach ($suffix in 'cbvs', 'srvs', 'tsrvs', 'tuavs') {
        $name = "bbbbbbbbbbbbbbbb.compute.$suffix"
        Set-FixtureFile "shaders/replace/$name" $suffix
        Set-FixtureFile "target/shader-replace/$name" $suffix
        "shader-replace/$name"
    }
    Set-FixtureFile "target/$odName" ('2' * 32)
    Set-FixtureFile 'target/shader-replace/nvidia-od/bbbbbbbbbbbbbbbb.compute.dxil' 'unrelated'
    Set-FixtureFile 'launcher/src-tauri/windows/hooks.nsh' '; fixture hooks'
    Set-FixtureFile 'launcher/src-tauri/windows/pin-taskbar.ps1' '# fixture pin script'
    Set-FixtureFile 'bin/pnpm.cmd' ("@echo off`r`n" + 'python -B "%~dp0fake_pnpm.py" %*' + "`r`n")
    $fakePnpm = @'
import json
import os
import pathlib
import sys

args = sys.argv[1:]
if args == ["--version"]:
    print("pnpm fake")
    raise SystemExit(0)
if args[:2] == ["tauri", "--version"]:
    print("tauri-cli fake")
    raise SystemExit(0)
def fail(message):
    print(message, file=sys.stderr)
    raise SystemExit(1)
if args[:2] != ["tauri", "build"]:
    fail("Unexpected pnpm arguments: " + " ".join(args))
if "--bundles" not in args or "nsis" not in args or "--locked" not in args:
    fail("Missing NSIS or locked arguments: " + " ".join(args))
config_path = pathlib.Path(args[args.index("--config") + 1])
config = json.loads(config_path.read_text(encoding="utf-8-sig"))
if config["build"].get("beforeBuildCommand") != "":
    fail("beforeBuildCommand is not empty")
if config["build"].get("runner", {}).get("cmd") != "cmd.exe":
    fail("no-op runner missing")
if config["bundle"].get("targets") != ["nsis"]:
    fail("bundle target is not nsis")
resources = config["bundle"]["resources"]
names = set(resources.values())
required = {"koelsch.exe", "README.md", "LICENSE", "scripts/get-runtimes.ps1",
            "shader-replace/191ecaed66eea3b1.compute.dxil",
            "shader-replace/nvidia-od/191ecaed66eea3b1.compute.dxil"}
if not required <= names:
    fail("missing resources: " + ", ".join(sorted(required - names)))
if "koelsch-launcher.exe" in names:
    fail("main binary is listed as a resource")
for source in resources:
    if not pathlib.Path(source).is_file():
        fail("missing resource source: " + source)
release = pathlib.Path(os.environ["CARGO_TARGET_DIR"]) / "release"
cargo = release / "larp-launcher.exe"
renamed = release / "koelsch-launcher.exe"
if not cargo.is_file():
    fail("larp-launcher.exe is missing before the Tauri rename")
os.replace(cargo, renamed)
version = json.loads(pathlib.Path("package.json").read_text())["version"]
setup = release / "bundle" / "nsis" / f"KOELSCH_{version}_x64-setup.exe"
setup.parent.mkdir(parents=True, exist_ok=True)
setup.write_bytes(b"MZ" + b"\0" * 1100000 + b"\xef\xbe\xad\xdeNullsoftInst" +
                  "KOELSCH".encode("utf-16le") + b"\0" * 8 + version.encode("utf-16le"))
log = os.environ.get("KOELSCH_FAKE_PNPM_LOG")
if log:
    with open(log, "w", encoding="utf-8") as stream:
        stream.write(f"resources={len(resources)}\n")
'@
    Set-FixtureFile 'bin/fake_pnpm.py' $fakePnpm
    $id = 'VODKA-BUILD-ID:aaaaaaaaaaaa-20260101000000;'
    Set-FixtureFile 'target/x86_64-pc-windows-msvc/release/koelsch.exe' $id
    Set-FixtureFile 'target/launcher/release/koelsch-launcher.exe' $id
    $native = Join-Path $target 'linux launcher'
    $header = [byte[]]::new(64)
    $header[0] = 127
    [Text.Encoding]::ASCII.GetBytes('ELF').CopyTo($header, 1)
    $header[4] = 2
    $header[5] = 1
    $header[6] = 1
    $header[16] = 3
    $header[18] = 62
    $stamp = $id + 'VODKA-SOURCE:' + ('a' * 40) + ':1.2.3;'
    $elf = [byte[]]($header + [Text.Encoding]::ASCII.GetBytes($stamp))
    [IO.File]::WriteAllBytes($native, $elf)
    $linuxBuild = @{ LinuxLauncher = $native; LinuxLauncherSha256 = (Get-FileHash -LiteralPath $native).Hash }
    & git.exe init --quiet $fixture
    if ($LASTEXITCODE) { throw 'Fixture git init failed.' }
    # Ignore only the baseline files and outputs. New inputs must remain visible.
    $baseline = Get-ChildItem -LiteralPath $fixture -Recurse -File |
        ForEach-Object { $_.FullName.Substring($fixture.Length).Replace('\', '/') }
    Set-FixtureFile '.git/info/exclude' (($baseline + @('/dist/', '/target/')) -join "`n")
    foreach ($i in 1..7) { Set-FixtureFile "launcher/src-tauri/icons/icon-$i.png" 'draft' }
    Set-FixtureFile 'dist/KOELSCH-Setup.msi' 'old installer'
    Set-FixtureFile 'dist/KOELSCH-Setup.exe' 'legacy installer'
    Set-FixtureFile 'dist/koelsch-win64.zip' 'old zip'
    Set-FixtureFile 'dist/koelsch-win64/README.md' 'old folder'
    $setup = Join-Path $fixture 'dist\KOELSCH-Setup.exe'
    $legacyMsi = Join-Path $fixture 'dist\KOELSCH-Setup.msi'
    $zip = Join-Path $fixture 'dist\koelsch-win64.zip'
    $handle = [IO.File]::Open($setup, 'Open', 'Read', 'None')
    try { Assert-PackageFailure 'KOELSCH-Setup\.exe' } finally { $handle.Dispose() }
    if ([IO.File]::ReadAllText($zip) -ne 'old zip') { throw 'Published zip with locked installer.' }
    if ([IO.File]::ReadAllText((Join-Path $fixture 'dist\koelsch-win64\README.md')) -ne 'old folder') {
        throw 'Did not restore the previous folder with locked installer.'
    }
    & {
        # Dot-source only the fixture copy, in an isolated scope, to exercise
        # the real environment helper without invoking cargo or pnpm.
        . $packager -TargetDir $target -SkipBuild -SkipInstaller
        $key = 'VODKA_FIXTURE_' + [guid]::NewGuid().ToString('N')
        try {
            Invoke-Build $fixture @{ $key = '1' } {
                if ([Environment]::GetEnvironmentVariable($key) -ne '1') { throw 'Variable not set.' }
                $LASTEXITCODE = 0
            }
            if ($null -ne [Environment]::GetEnvironmentVariable($key)) { throw 'Absent variable became empty.' }
            [Environment]::SetEnvironmentVariable($key, 'prior')
            try {
                Invoke-Build $fixture @{ $key = $null } {
                    if ($null -ne [Environment]::GetEnvironmentVariable($key)) { throw 'Variable not removed.' }
                    throw 'Simulated command failure.'
                }
                throw 'Ignored command failure.'
            } catch {
                if ($_.Exception.Message -ne 'Simulated command failure.') { throw }
            }
            if ([Environment]::GetEnvironmentVariable($key) -ne 'prior') { throw 'Variable not restored.' }
        } finally {
            Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue
        }
    }
    if (Test-Path -LiteralPath $setup) { throw 'Stale installer survived.' }
    if (Test-Path -LiteralPath $legacyMsi) { throw 'Stale Windows Installer package survived.' }
    $sums = [IO.File]::ReadAllText((Join-Path $fixture 'dist\SHA256SUMS.txt')).Trim()
    $expectedSums = @(
        "$((Get-FileHash -LiteralPath $zip).Hash)  koelsch-win64.zip"
        "$((Get-FileHash -LiteralPath (Join-Path $fixture 'dist\koelsch.exe')).Hash)  koelsch.exe"
    )
    if ($sums -ne ($expectedSums -join "`n")) { throw 'Incorrect sums.' }
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $scripts = @($archive.Entries.FullName -like 'linux/*')
        if (Compare-Object $linux $scripts) { throw "Unexpected Linux files: $scripts" }
        $shaders = @($archive.Entries.FullName -like 'shader-replace/*')
        $expected = @('shader-replace/bbbbbbbbbbbbbbbb.compute.dxil', "shader-replace/$shadow.dxil", $odName) + $sidecars
        if (Compare-Object $expected $shaders) {
            throw "Unexpected packaged shaders: $shaders"
        }
        $reader = [IO.StreamReader]::new($archive.GetEntry($odName).Open())
        try {
            if ($reader.ReadToEnd() -ne ('2' * 32)) { throw 'Wrong Blackwell shader in ZIP.' }
        } finally { $reader.Dispose() }
    } finally { $archive.Dispose() }

    # The installer path builds the NSIS setup through pnpm and the Tauri CLI.
    Set-FixtureFile 'dist/KOELSCH-Setup.msi' 'old installer'
    Set-FixtureFile 'dist/KOELSCH-Setup.exe' 'old setup'
    $oldPath = $env:PATH
    $oldFakeLog = $env:KOELSCH_FAKE_PNPM_LOG
    try {
        $env:PATH = "$fakeBin;$oldPath"
        $env:KOELSCH_FAKE_PNPM_LOG = $fakeLog
        & $packager -TargetDir $target -SkipBuild
    } finally {
        $env:PATH = $oldPath
        if ($null -eq $oldFakeLog) { Remove-Item -LiteralPath Env:KOELSCH_FAKE_PNPM_LOG -ErrorAction SilentlyContinue }
        else { $env:KOELSCH_FAKE_PNPM_LOG = $oldFakeLog }
    }
    if (-not (Test-Path -LiteralPath $setup)) { throw 'NSIS setup was not published.' }
    $setupBytes = [IO.File]::ReadAllBytes($setup)
    if ($setupBytes.Length -le 1MB -or $setupBytes[0] -ne 0x4D -or $setupBytes[1] -ne 0x5A) {
        throw 'Published setup is not the expected NSIS fixture.'
    }
    if (Test-Path -LiteralPath $legacyMsi) { throw 'Stale Windows Installer package survived installer packaging.' }
    if (-not (Test-Path -LiteralPath $fakeLog -PathType Leaf)) { throw 'Fake pnpm did not run.' }
    $logText = Get-Content -Raw -LiteralPath $fakeLog
    if ($logText -notmatch 'resources=(\d+)') { throw 'Fake pnpm did not inspect the NSIS resources.' }
    $resourceCount = [int]$Matches[1]
    if ($resourceCount -lt 15) { throw "Too few NSIS resources: $resourceCount." }
    $sums = @(Get-Content -LiteralPath (Join-Path $fixture 'dist\SHA256SUMS.txt'))
    $expectedSums = @(
        "$((Get-FileHash -LiteralPath $zip).Hash)  koelsch-win64.zip"
        "$((Get-FileHash -LiteralPath (Join-Path $fixture 'dist\koelsch.exe')).Hash)  koelsch.exe"
        "$((Get-FileHash -LiteralPath $setup).Hash)  KOELSCH-Setup.exe"
    )
    if (Compare-Object $expectedSums $sums) { throw "Incorrect installer sums: $sums" }

    # An old archive on disk must not join a Windows-only build.
    $linuxName = 'koelsch-linux-x86_64.tar.gz'
    $linuxArchive = Join-Path $fixture "dist\$linuxName"
    Set-FixtureFile "dist/$linuxName" 'old archive'
    $sums = @(Get-Content -LiteralPath (Join-Path $fixture 'dist\SHA256SUMS.txt'))
    $expectedSums = @(
        "$((Get-FileHash -LiteralPath $zip).Hash)  koelsch-win64.zip"
        "$((Get-FileHash -LiteralPath (Join-Path $fixture 'dist\koelsch.exe')).Hash)  koelsch.exe"
        "$((Get-FileHash -LiteralPath $setup).Hash)  KOELSCH-Setup.exe"
    )
    if (Compare-Object $expectedSums $sums) { throw "Unexpected Windows sums: $sums" }

    foreach ($bad in @(
        @{},
        @{ LinuxLauncher = "$native.missing"; LinuxLauncherSha256 = $linuxBuild.LinuxLauncherSha256 },
        @{ LinuxLauncher = $native; LinuxLauncherSha256 = '0' * 64 },
        @{ LinuxLauncher = $native; LinuxLauncherSha256 = $linuxBuild.LinuxLauncherSha256; BuildId = 'aaaaaaaaaaaa-20260101000001' }
    )) {
        try {
            & $packager -TargetDir $target -SkipBuild -SkipInstaller -WithLinux @bad
            throw 'A broken launcher was packaged'
        } catch {
            if ($_.Exception.Message -notmatch 'Pass -LinuxLauncher|Missing Linux Tauri launcher|SHA-256 mismatch|BuildId differs') { throw }
        }
        if ([IO.File]::ReadAllText($linuxArchive) -ne 'old archive') { throw 'Failed build replaced the archive' }
    }
    & $packager -TargetDir $target -SkipBuild -SkipInstaller -WithLinux @linuxBuild
    $sums = @(Get-Content -LiteralPath (Join-Path $fixture 'dist\SHA256SUMS.txt'))
    $expectedSums = @(
        "$((Get-FileHash -LiteralPath $zip).Hash)  koelsch-win64.zip"
        "$((Get-FileHash -LiteralPath (Join-Path $fixture 'dist\koelsch.exe')).Hash)  koelsch.exe"
        "$((Get-FileHash -LiteralPath $linuxArchive).Hash)  $linuxName"
    )
    if (Compare-Object $expectedSums $sums) { throw "Incorrect combined sums: $sums" }
    $names = @($sums | ForEach-Object { ($_ -split '  ', 2)[1] })
    if (Compare-Object @('koelsch-win64.zip', 'koelsch.exe', $linuxName) $names) { throw "Unexpected combined sums: $sums" }
    $entries = @(python -B -c "import sys, tarfile; print(*tarfile.open(sys.argv[1]).getnames(), sep='\n')" $linuxArchive)
    if ($LASTEXITCODE -or 'koelsch/koelsch-launcher' -notin $entries -or
        @($entries -like '*launcher*').Count -ne 1 -or @($entries -like '*.py').Count -ne 0 -or
        (Compare-Object @($expected | ForEach-Object { "koelsch/$_" }) @($entries -like 'koelsch/shader-replace/*.*'))) {
        throw "Incorrect Linux archive: $entries"
    }
    [IO.File]::Delete($linuxArchive)

    $odPath = Join-Path $fixture "target/$odName"
    Remove-Item -LiteralPath $odPath
    Assert-PackageFailure 'Missing shader output .*nvidia-od'
    Set-FixtureFile "target/$odName" 'short'
    Assert-PackageFailure 'nvidia-od.*incomplete or stale'
    Set-FixtureFile "target/$odName" ('0' * 32)
    Assert-PackageFailure 'identical to the optimized shader'
    Set-FixtureFile "target/$odName" ('2' * 32)
    [IO.File]::SetLastWriteTimeUtc($odPath, [DateTime]::UtcNow.AddDays(-1))
    Assert-PackageFailure 'nvidia-od.*incomplete or stale'
    Set-FixtureFile "target/$odName" ('2' * 32)
    $extra = 'dist/koelsch-win64/shader-replace/nvidia-od/bbbbbbbbbbbbbbbb.compute.dxil'
    Set-FixtureFile $extra 'user file'
    Assert-PackageFailure 'Move .*nvidia-od.*bbbbbbbbbbbbbbbb'
    Remove-Item -LiteralPath (Join-Path $fixture $extra)
    & $packager -TargetDir $target -SkipBuild -SkipInstaller
    if (Test-Path -LiteralPath $linuxArchive) { throw 'Stale Linux package survived.' }

    Set-FixtureFile $lock ("[[package]]`n$package" -replace '1\.2\.3', '1.2.4')
    Assert-PackageFailure 'Versions disagree: .*Cargo\.lock=1\.2\.4'
    Set-FixtureFile $lock ("[[package]]`n$package" -replace 'larp-launcher', 'other')
    Assert-PackageFailure 'Expected one larp-launcher package'
    Set-FixtureFile $lock "[[package]]`n$package"
    Set-FixtureFile 'launcher/package.json' '{}'
    Assert-PackageFailure 'Versions disagree'
    Set-FixtureFile 'launcher/package.json' '{"version":"1.2.3"}'
    foreach ($bad in 'missing', "$list];", ($list + '"aaaaaaaaaaaaaaaa.pixel", UNKNOWN];')) {
        Set-FixtureFile $rust $bad
        Assert-PackageFailure 'RETIRED'
    }
    Set-FixtureFile $rust ($list + '"aaaaaaaaaaaaaaaa.pixel"];')
    Set-FixtureFile 'launcher/src-tauri/icons/icon-8.png' 'unexpected'
    Assert-PackageFailure '\?\? launcher/src-tauri/icons/icon-8\.png'
    Remove-Item -LiteralPath (Join-Path $fixture 'launcher/src-tauri/icons/icon-8.png')
    Set-FixtureFile 'shaders/replace/local.hlsli' 'untracked'
    Assert-PackageFailure '\?\? shaders/replace/local\.hlsli'
    Set-FixtureFile 'target/shader-replace/bbbbbbbbbbbbbbbb.compute.dxil' ('1' * 32)
    Set-FixtureFile "target/shader-replace/$shadow.dxil" ('0' * 32)
    Set-FixtureFile "target/$odName" ('2' * 32)
    & $packager -TargetDir $target -SkipBuild -SkipInstaller -AllowDirty
    Write-Host 'Release packaging checks passed.'
} finally {
    Remove-Item -LiteralPath $fakeLog -ErrorAction SilentlyContinue
    if ((Test-Path -LiteralPath $fixture) -and (Resolve-Path -LiteralPath $fixture).ProviderPath -eq $fixture -and
        $fixture.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase)) {
        Remove-Item -LiteralPath $fixture -Recurse -Force
    }
}
