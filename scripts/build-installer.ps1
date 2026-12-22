#requires -Version 5.1
<#
.SYNOPSIS
Builds KOELSCH-Setup.msi with WiX Toolset 5 from a staged release payload.
.DESCRIPTION
Generates one MSI component per payload file with an HKCU registry keypath and
a stable component GUID. Both the release script and the installer tests call
this script so the MSI layout has one authoring path.
.EXAMPLE
.\scripts\build-installer.ps1 -Wix wix.exe -Version 0.1.1 -PayloadDir dist\koelsch-win64 -IconPath launcher\src-tauri\icons\icon.ico -OutFile dist\KOELSCH-Setup.msi
#>
param(
    [Parameter(Mandatory = $true)][string]$Wix,
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$PayloadDir,
    [Parameter(Mandatory = $true)][string]$IconPath,
    [Parameter(Mandatory = $true)][string]$OutFile
)

$ErrorActionPreference = 'Stop'
$payload = (Get-Item -LiteralPath $PayloadDir).FullName
if (-not (Test-Path -LiteralPath $payload -PathType Container)) {
    throw "Payload folder '$PayloadDir' was not found."
}
$icon = (Get-Item -LiteralPath $IconPath).FullName
if (-not (Test-Path -LiteralPath $icon -PathType Leaf)) {
    throw "Icon file '$IconPath' was not found."
}
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)

function Get-StableGuid([string]$Text) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $bytes = $sha.ComputeHash([Text.Encoding]::UTF8.GetBytes("KOELSCH-Setup/1.0:$Text"))[0..15]
    } finally {
        $sha.Dispose()
    }
    $bytes[7] = ($bytes[7] -band 0x0f) -bor 0x50
    $bytes[8] = ($bytes[8] -band 0x3f) -bor 0x80
    $hex = -join ($bytes | ForEach-Object { $_.ToString('x2') })
    ('{' + $hex.Substring(0, 8) + '-' + $hex.Substring(8, 4) + '-' + $hex.Substring(12, 4) + '-' +
        $hex.Substring(16, 4) + '-' + $hex.Substring(20, 12) + '}').ToUpperInvariant()
}

function Get-DirectoryId([string]$Folder) {
    'd_' + ($Folder -replace '[^a-zA-Z0-9_]', '_')
}

function Get-RemoveFolderId([string]$Folder) {
    'rm_' + ($Folder -replace '[^a-zA-Z0-9_]', '_')
}

function Add-DirectoryXml($Nodes, [string]$Prefix, [string]$Indent, [System.Collections.Generic.List[string]]$Lines) {
    foreach ($name in @($Nodes.Keys | Sort-Object)) {
        $folder = if ($Prefix) { "$Prefix/$name" } else { $name }
        $id = Get-DirectoryId $folder
        if ($Nodes[$name].Count -eq 0) {
            $Lines.Add($Indent + '<Directory Id="' + $id + '" Name="' + $name + '" />')
        } else {
            $Lines.Add($Indent + '<Directory Id="' + $id + '" Name="' + $name + '">')
            Add-DirectoryXml $Nodes[$name] $folder ($Indent + '  ') $Lines
            $Lines.Add($Indent + '</Directory>')
        }
    }
}

$entries = @(Get-ChildItem -LiteralPath $payload -File -Recurse |
    ForEach-Object { $_.FullName.Substring($payload.Length + 1).Replace('\', '/') } |
    Sort-Object)
if (-not $entries.Count) { throw "Payload folder '$PayloadDir' is empty." }

$folders = @{}
$usedIds = @{}
foreach ($entry in $entries) {
    if ($entry -cnotmatch '^[a-zA-Z0-9_./-]+$' -or $entry.Contains('..')) {
        throw "Unexpected package name: $entry"
    }
    $parts = $entry.Split('/')
    foreach ($part in $parts) {
        if (-not $part -or $part -notmatch '^[a-zA-Z0-9_.-]+$' -or $part -eq '.' -or $part -eq '..') {
            throw "Unexpected package name: $entry"
        }
    }
    if ($parts.Count -gt 1) {
        $folder = ($parts[0..($parts.Count - 2)] -join '/')
        $folders[$folder] = $true
    }
    foreach ($prefix in 'c_', 'f_') {
        $id = $prefix + ($entry -replace '[^a-zA-Z0-9_]', '_')
        if ($id.Length -gt 72) { throw "Package identifier too long for WiX: $entry" }
        if ($usedIds.ContainsKey($id)) { throw "Package identifier collision: $entry" }
        $usedIds[$id] = $true
    }
}

$tree = @{}
foreach ($folder in $folders.Keys) {
    $node = $tree
    foreach ($part in $folder.Split('/')) {
        if (-not $node.ContainsKey($part)) { $node[$part] = @{} }
        $node = $node[$part]
    }
}

$directoryLines = New-Object System.Collections.Generic.List[string]
Add-DirectoryXml $tree '' '      ' $directoryLines

$componentLines = New-Object System.Collections.Generic.List[string]
$componentLines.Add('      <Component Id="PayloadCleanup" Directory="INSTALLFOLDER" Guid="' + (Get-StableGuid 'PayloadCleanup') + '">')
$componentLines.Add('        <RegistryValue Root="HKCU" Key="Software\KOELSCH\Components" Name="PayloadCleanup" Type="integer" Value="1" KeyPath="yes" />')
foreach ($folder in @($folders.Keys | Sort-Object @{ Expression = { $_.Split('/').Count }; Descending = $true }, @{ Expression = { $_ } })) {
    $componentLines.Add('        <RemoveFolder Id="' + (Get-RemoveFolderId $folder) + '" Directory="' + (Get-DirectoryId $folder) + '" On="uninstall" />')
}
$componentLines.Add('      </Component>')

foreach ($entry in $entries) {
    $parts = $entry.Split('/')
    $id = 'c_' + ($entry -replace '[^a-zA-Z0-9_]', '_')
    $fileId = 'f_' + ($entry -replace '[^a-zA-Z0-9_]', '_')
    $directory = if ($parts.Count -eq 1) { 'INSTALLFOLDER' } else { Get-DirectoryId ($parts[0..($parts.Count - 2)] -join '/') }
    $source = $entry.Replace('/', '\')
    $componentLines.Add('      <Component Id="' + $id + '" Directory="' + $directory + '" Guid="' + (Get-StableGuid $id) + '">')
    $componentLines.Add('        <File Id="' + $fileId + '" Source="$(var.PayloadDir)\' + $source + '" KeyPath="no" />')
    $componentLines.Add('        <RegistryValue Root="HKCU" Key="Software\KOELSCH\Components" Name="' + $id + '" Type="integer" Value="1" KeyPath="yes" />')
    $componentLines.Add('      </Component>')
}

$lines = New-Object System.Collections.Generic.List[string]
$lines.Add('<?xml version="1.0" encoding="utf-8"?>')
$lines.Add('<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">')
$lines.Add('  <Fragment>')
if ($directoryLines.Count) {
    $lines.Add('    <DirectoryRef Id="INSTALLFOLDER">')
    foreach ($line in $directoryLines) { $lines.Add($line) }
    $lines.Add('    </DirectoryRef>')
} else {
    $lines.Add('    <DirectoryRef Id="INSTALLFOLDER" />')
}
$lines.Add('  </Fragment>')
$lines.Add('  <Fragment>')
$lines.Add('    <ComponentGroup Id="PayloadComponents">')
foreach ($line in $componentLines) { $lines.Add($line) }
$lines.Add('    </ComponentGroup>')
$lines.Add('  </Fragment>')
$lines.Add('</Wix>')

$temp = Join-Path ([IO.Path]::GetTempPath()) ('koelsch-setup-' + [guid]::NewGuid().ToString('N'))
try {
    [void][IO.Directory]::CreateDirectory($temp)
    # WiX's native cabinet tool fails (WIX0001, closed pipe) when a source path
    # is long. Copy the payload, icon and source into this short temp folder.
    $stagedPayload = Join-Path $temp 'payload'
    [void][IO.Directory]::CreateDirectory($stagedPayload)
    foreach ($item in Get-ChildItem -LiteralPath $payload -Force) {
        Copy-Item -LiteralPath $item.FullName -Destination $stagedPayload -Recurse -Force
    }
    $stagedIcon = Join-Path $temp 'icon.ico'
    Copy-Item -LiteralPath $icon -Destination $stagedIcon -Force
    $wxs = Join-Path $temp 'koelsch-setup.wxs'
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'koelsch-setup.wxs') -Destination $wxs -Force
    $payloadWxs = Join-Path $temp 'payload.wxs'
    [IO.File]::WriteAllText($payloadWxs, (($lines -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
    $built = Join-Path $temp 'setup.msi'

    $parent = Split-Path -Parent $output
    if ($parent) { [void][IO.Directory]::CreateDirectory($parent) }
    $msiVersion = ($Version -split '-', 2)[0]
    # CloseApplication is in the WiX util extension. Restore the pinned version
    # if this machine does not have it cached, so clean checkouts can build.
    $previousErrorAction = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $extensions = @(& $Wix extension list -g 2>$null | ForEach-Object { $_.Trim() })
        if ($LASTEXITCODE -eq 0 -and $extensions -contains 'WixToolset.Util.wixext 5.0.2') {
            $extensionExit = 0
        } else {
            & $Wix extension add -g 'WixToolset.Util.wixext/5.0.2'
            $extensionExit = $LASTEXITCODE
        }
    } finally {
        $ErrorActionPreference = $previousErrorAction
    }
    if ($extensionExit -ne 0) {
        throw "WiX util extension 5.0.2 could not be installed. Run: '$Wix' extension add -g WixToolset.Util.wixext/5.0.2"
    }
    & $Wix build $wxs $payloadWxs -o $built -arch x64 -ext 'WixToolset.Util.wixext/5.0.2' -d 'ExplicitPayload=1' -d "Version=$msiVersion" -d "FullVersion=$Version" -d "PayloadDir=$stagedPayload" -d "IconPath=$stagedIcon" -pdbtype none
    if ($LASTEXITCODE -ne 0) { throw "WiX build failed with exit code $LASTEXITCODE." }
    if (-not (Test-Path -LiteralPath $built -PathType Leaf) -or (Get-Item -LiteralPath $built).Length -eq 0) {
        throw "Installer '$output' was not created."
    }
    Copy-Item -LiteralPath $built -Destination $output -Force
} finally {
    if ($temp -and (Test-Path -LiteralPath $temp)) { Remove-Item -LiteralPath $temp -Recurse -Force }
}
