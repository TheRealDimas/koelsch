<#
.SYNOPSIS
Downloads and verifies the Windows x64 runtimes from their publishers.
.PARAMETER Destination
Directory containing koelsch.exe. Defaults to the parent of the scripts directory.
.PARAMETER Components
Runtimes to install as an array or comma-separated list.
Defaults to D3D12, DLSS, Streamline, MFG, FSR, XeSS, and SDL3.
Use DLSSRR, DLSSLATEWARP, and DLSSINT8 to install the optional DLSS runtimes.
Use NTC, RTXIO, AFTERMATH, and NVAPI to install the optional NVIDIA RTX runtimes.
Use IGCL to verify the Intel graphics driver ControlLib.dll and install Agility D3D12Core.dll.
Use AMDFIDELITYFX, AMDANTILAG2, and AMDAGS to install the optional AMD Radeon runtimes.
NVAPI checks the driver's nvapi64.dll and installs Agility D3D12Core.dll.
IGCL checks the Intel driver's ControlLib.dll and installs Agility D3D12Core.dll.
.EXAMPLE
.\scripts\get-runtimes.ps1 -Components D3D12,DLSS,Streamline,MFG,SDL3
.EXAMPLE
.\scripts\get-runtimes.ps1 -Components DLSSRR,DLSSINT8
.EXAMPLE
.\scripts\get-runtimes.ps1 -Destination F:\Games\larp-60fps -WhatIf
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    [string]$Destination,
    [ArgumentCompleter({
        param($command, $parameter, $word)
        'D3D12', 'DLSS', 'DLSSRR', 'DLSSLATEWARP', 'DLSSINT8', 'Streamline', 'MFG', 'FSR', 'AMDFIDELITYFX', 'AMDANTILAG2', 'AMDAGS', 'XeSS', 'SDL3', 'NTC', 'RTXIO', 'AFTERMATH', 'NVAPI', 'IGCL' -like "$word*"
    })]
    [string[]]$Components = @('D3D12', 'DLSS', 'Streamline', 'MFG', 'FSR', 'XeSS', 'SDL3'),
    [switch]$Help
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ($Help) {
    Get-Help $PSCommandPath -Detailed
    return
}

function New-RuntimeFile {
    param([string]$Name, [string]$Sha256, [string]$Source = $Name)

    @{ Name = $Name; Sha256 = $Sha256; Source = $Source }
}

$dlss = 'https://github.com/NVIDIA/DLSS/raw/9981c6350dc58c0ce21f024fd65e31e851c31689'
$fsr = 'https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX'
$amdFidelityFx = 'https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/v1.1.4/PrebuiltSignedDLL'
$amdAgs = 'https://github.com/GPUOpen-LibrariesAndSDKs/AGS_SDK/raw/v6.3.1/ags_lib/lib'
$runtimes = @{
    D3D12 = @{
        Label = 'Microsoft Direct3D 12 Agility SDK 1.620.2'
        Folder = 'D3D12'
        Signer = 'Microsoft Corporation'
        Archive = 'https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.620.2/microsoft.direct3d.d3d12.1.620.2.nupkg'
        ArchiveSha256 = '70489669C2BBEAF318B62D72B0AC3E753D521387BFC848C9763791C4E920BFCC'
        Files = @(
            (New-RuntimeFile 'D3D12Core.dll' '70A6D47D335B4A15180544C01A35B84474522A369DC582D85FE057313A3AEAA0' 'build/native/bin/x64/D3D12Core.dll')
            (New-RuntimeFile 'LICENSE.txt' 'C30B054818F141F016901BBB6260069BED3BDB0EE30BBAD52F389258EC1A50AF')
            (New-RuntimeFile 'LICENSE-CODE.txt' '903DF5512F7D02609FED0C780A9B704F5A3EEB6E4D84EBE42A29845C81899A3C')
        )
    }
    DLSS = @{
        Label = 'NVIDIA DLSS 310.9.16'
        Folder = 'dlss'
        Signer = 'NVIDIA Corporation'
        Base = $dlss
        Files = @(
            (New-RuntimeFile 'nvngx_dlss.dll' 'D00B5B0AB29C3CA101B70C3A5ECB3A01B7EF33766A3383A28A18623083E6123E' 'lib/Windows_x86_64/rel/nvngx_dlss.dll')
            (New-RuntimeFile 'LICENSE.txt' 'D4216E39EBEF5F9B50A6712EBB37BEEB5379862A67733A9999C651F21592AAF0')
        )
    }
    DLSSRR = @{
        Label = 'NVIDIA DLSS Ray Reconstruction 310.9.16'
        Folder = 'dlss'
        Signer = 'NVIDIA Corporation'
        Base = "$dlss/lib/Windows_x86_64/rel"
        Files = @(
            (New-RuntimeFile 'nvngx_dlssd.dll' 'b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee')
        )
    }
    DLSSLATEWARP = @{
        Label = 'NVIDIA Reflex 2 Frame Warp 310.7'
        Folder = 'dlss'
        Signer = 'NVIDIA Corporation'
        Base = 'https://github.com/skuza-oss/vodka-runtimes/releases/download/latewarp-310.7'
        Files = @(
            (New-RuntimeFile 'nvngx_latewarp.dll' '4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2')
        )
    }
    DLSSINT8 = @{
        Label = 'DLSS INT8 Accelerator 0.4.3-bugfix2'
        Folder = 'dlss-int8'
        Archive = 'https://github.com/sdli1995/dlssg_for_sm86/releases/download/0.4.3-bugfix2/dlssg-release-0.4.3-bugfix2-x64.zip'
        ArchiveSha256 = '032735c063d372d52961ca4583d449fa2f800be74d5d6373da3ee9b574bc0860'
        Files = @(
            (New-RuntimeFile 'dlssg_sm86.dll' '898190fe1521027cd6b3a2a881a2558a993be7dbf9c94ec90c6128e36f634a56' 'version.dll')
            (New-RuntimeFile 'dlssg_sm86/backend/sm86_backend.dll' '2e73ff16db16cf75bd9aecfdbe918520c112db4595572602bab0be311e472fdb')
            (New-RuntimeFile 'dlssg_sm86/kernels/fg_kernels.dll' '1b98a185873edefbfac0fbc2874b1da85289b84c963d340f87c7cc5e7eaff7b3')
            (New-RuntimeFile 'dlssg_sm86/runtime/nvngx_dlssg.dll' 'cadee1aa6db3907babdc3285da2aebc4553d92b89c38ba3eae8abd8bba1bea72')
            (New-RuntimeFile 'dlssg_sm86/sr/nvngx_dlss.dll' '858ccff96360c3098db9264cd6f13d04a027e09b6ce7ad5bbc297570e824b4f2')
            (New-RuntimeFile 'dlssg_sm86/sr/sr_kernels.dll' 'da77fb2ee39137145545511b68a179c85942b32615ddc615dcc4807a9c48801c')
            (New-RuntimeFile 'dlssg_sm86/rr/nvngx_dlssd.dll' '8be37e0da7a04852a84e45315f7d231ca59a3c3c71f6b4ea9680e883966b3cbf')
            (New-RuntimeFile 'dlssg_sm86/rr/rr_kernels.dll' '66450c1e516c8341323adb95eb4b872b8165ee6bec0edc0c7919368c94d4cc7a')
            (New-RuntimeFile 'THIRD_PARTY_NOTICES.txt' '4963071aad4988b4b2323a35eb36ae0fbb23faba3d50be03cf0d85313f5206b9')
        )
    }
    Streamline = @{
        Label = 'NVIDIA Streamline 2.14.16'
        Folder = 'streamline'
        Signer = 'NVIDIA Corporation'
        Archive = 'https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip'
        ArchiveSha256 = '32041E51DB0CAB709A271B72A352281B690C2ABBD669A827809401A5DD23956B'
        Files = @(
            (New-RuntimeFile 'sl.interposer.dll' 'B1D7395AEBD7B9722841D64DCF7433680020B6A8E421F851C16D5BA0C2182EDF' 'bin/x64/sl.interposer.dll')
            (New-RuntimeFile 'sl.common.dll' '38EEA3B4209AFC455636EA372B5933D65FCC13BECEC6C84D101DCFC4D8648F75' 'bin/x64/sl.common.dll')
            (New-RuntimeFile 'sl.dlss_g.dll' '3ED9538DF724993BEA8A050195A6A78B9C8C8A566D5B05ADE477AAB3C390E90F' 'bin/x64/sl.dlss_g.dll')
            (New-RuntimeFile 'sl.reflex.dll' '443577E869352436FF7EC8F4D9C90418D3E95368436CE219261E0F4F07A38122' 'bin/x64/sl.reflex.dll')
            (New-RuntimeFile 'sl.pcl.dll' '5698C38E722318681F215C9FE68E45B9BEDD51378ACC699D8EEE26E961E57770' 'bin/x64/sl.pcl.dll')
            (New-RuntimeFile 'nvngx_dlssg.dll' '8D59D49B36410DD6B62FEF2503A5871D347415BD85D943FA0848563A95DD50C7' 'bin/x64/nvngx_dlssg.dll')
            (New-RuntimeFile 'license.txt' '7B6F23E7D6F3AD6292F9308D2B42CDC3D82AE4E9B2ABB55F230279D83BEDD43D')
            (New-RuntimeFile '3rd-party-licenses.md' 'CB251639994465F31D2178C16ACEDF1FF4F9CEF1C370A09782ED36D4C86C1DCA')
            (New-RuntimeFile 'nvngx_dlss.license.txt' '3027F23CA5A46DD9CB8183FBD522983A86F64D7DAAC5982912BF9F214671F294' 'bin/x64/nvngx_dlss.license.txt')
            (New-RuntimeFile 'reflex.license.txt' 'EBF83C07FB3B2939908C3795D887AFDE3161C89A28BA391724EFC784CE1BDABE' 'bin/x64/reflex.license.txt')
        )
    }
    MFG = @{
        Label = 'Universal MFG-Unlocker 1.7.3 (dashdogy/MFG-Unlocker)'
        Folder = 'mfg'
        Archive = 'https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.3/MFGUnlocker-v1.7.3.zip'
        ArchiveSha256 = '004A22747FD00AA0EA906B5D9A6F2F7EF35578631B7F3849DA73CBA811CD1222'
        Files = @(
            (New-RuntimeFile 'MFGUnlocker.dll' 'AE31D1D40AD47C017E7A61C94B40EE828475EBC544BF4A84711C70B7FA46DB7C')
        )
    }
    FSR = @{
        Label = 'AMD FidelityFX SDK 2.4.0'
        Folder = 'fsr'
        Signer = 'Advanced Micro Devices'
        Base = $fsr
        Files = @(
            (New-RuntimeFile 'amd_fidelityfx_loader_dx12.dll' 'E2191D3C0828BE45EB8AFFD4E3EC0378F2293ADC345B772A7170EDCF3B021ECB' 'signedbin/amd_fidelityfx_loader_dx12.dll')
            (New-RuntimeFile 'amd_fidelityfx_upscaler_dx12.dll' 'AAD4FCCCCB29084A655F9A4F9F613BD22C8C03FB4A0F8840148CC6543B4CCACE' 'signedbin/amd_fidelityfx_upscaler_dx12.dll')
            (New-RuntimeFile 'amd_fidelityfx_framegeneration_dx12.dll' 'E6843252F58B0341A0D80F6A20BC0D840643EE95BC48C22CAC08745344577BB6' 'signedbin/amd_fidelityfx_framegeneration_dx12.dll')
            (New-RuntimeFile 'LICENSE.md' '32357259B965D6A8001E9E508BA60EDA6034027C5923A7D226FFBAFF813C2BFB' 'docs/license.md')
        )
    }
    AMDFIDELITYFX = @{
        Label = 'AMD FidelityFX SDK Runtime (FSR 3.1/4, Frame Gen, Denoiser & Brixelizer)'
        Folder = 'amd-fidelityfx'
        Signer = 'Advanced Micro Devices'
        Base = $amdFidelityFx
        Files = @(
            (New-RuntimeFile 'amd_fidelityfx_dx12.dll' '12A5081257EC95B0B53AD51B4A87FB3C03F97FE0BBB59F9496968F8D50EF93A6')
            (New-RuntimeFile 'ffx_fsr3_x64.dll' '12A5081257EC95B0B53AD51B4A87FB3C03F97FE0BBB59F9496968F8D50EF93A6' 'amd_fidelityfx_dx12.dll')
        )
    }
    AMDANTILAG2 = @{
        Label = 'AMD Anti-Lag 2 SDK'
        Folder = 'amd-antilag2'
        Signer = 'Advanced Micro Devices'
        Base = $amdAgs
        Files = @(
            (New-RuntimeFile 'amd_ags_x64.dll' '482B241EA855FDD59AAA7687C385CE4165B5340857E6A0E6D15BA27ECB65EE70')
            (New-RuntimeFile 'ffx_antilag2_x64.dll' '482B241EA855FDD59AAA7687C385CE4165B5340857E6A0E6D15BA27ECB65EE70' 'amd_ags_x64.dll')
        )
    }
    AMDAGS = @{
        Label = 'AMD GPU Services (AGS) & Radeon GPU Detective (RGD)'
        Folder = 'amd-ags-rgd'
        Signer = 'Advanced Micro Devices'
        Base = $amdAgs
        Files = @(
            (New-RuntimeFile 'amd_ags_x64.dll' '482B241EA855FDD59AAA7687C385CE4165B5340857E6A0E6D15BA27ECB65EE70')
        )
    }
    XeSS = @{
        Label = 'Intel XeSS SDK 3.0.2'
        Folder = 'xess'
        Signer = 'Intel Corporation'
        Archive = 'https://github.com/intel/xess/releases/download/v3.0.2/XeSS_SDK_3.0.2.zip'
        ArchiveSha256 = '88B8A373F30E33F3558A77A93E634F11B8132FC3047EA1A8EDEEAD32B8471990'
        Files = @(
            (New-RuntimeFile 'libxess.dll' '251659DD84A3E84DE67C886A4186E01F3ECA49B00641906FE38BB6B807E5D5B7' 'bin/libxess.dll')
            (New-RuntimeFile 'libxess_fg.dll' 'EC5E0C65E075570C6EDE72618BB666D0BE0C2E10B2EA9762C0FE8CB8E375AB27' 'bin/libxess_fg.dll')
            (New-RuntimeFile 'libxell.dll' 'D2030DCD694FDA8F2EC7E044B13E6DB8F0B56D4BA9113A5EFAD334E3F3DED8C7' 'bin/libxell.dll')
            (New-RuntimeFile 'LICENSE.txt' '784BE42C39A4A4D03CF85D88E15E59D75828FCA773CE45B8DBFFFBD7EAF208DF' 'LICENSE.txt')
        )
    }
    SDL3 = @{
        Label = 'SDL3 3.4.20'
        Archive = 'https://github.com/libsdl-org/SDL/releases/download/release-3.4.20/SDL3-3.4.20-win32-x64.zip'
        ArchiveSha256 = '368BED8B24E44AD9EA372990814F2343FCFB9E468ABB7F8F4A3BC146C7304752'
        Files = @(
            (New-RuntimeFile 'SDL3.dll' '66844F10251CC1C10619ED5D8E4E3224F564900EE6D69BA87D63DE782ADDAE40')
            (New-RuntimeFile 'sdl3-license.txt' '1C040B8271B37E5076359F8FD54240E371114112924D2DF81EF87C7D6A1DFDFD' 'LICENSE.txt')
        )
    }
    NTC = @{
        Label = 'NVIDIA RTX Neural Texture Compression (NTC) 0.10.1 Beta'
        Folder = ''
        Archive = 'https://github.com/NVIDIA-RTX/RTXNTC/releases/download/v0.10.1-beta/RTXNTC_windows_x64_v0.10.1b.zip'
        ArchiveSha256 = 'CE87104DF62184FD035B4B56FE6FFEA870FAF82DA86295EC5EE6B1909AED9EED'
        Files = @(
            (New-RuntimeFile 'rtx_ntc.dll' '52FFC8A52966F2DDAC32AAE8FACC6D70AA06852524C588B93275C84ACC81189E' 'bin/windows-x64/libntc.dll')
            (New-RuntimeFile 'ntc-license.txt' '6E0EC32206E3036644A5832442755149C44446934B2F58271104AF1A962AE61F' 'LICENSE.txt')
            (New-RuntimeFile 'ntc-third-party-licenses.txt' 'C78D6EA2F3154705EBC84246C9EB0C419BCB362B256F4381CBD37E5B5ED1DCDE' 'ThirdPartyLicenses.txt')
        )
    }
    RTXIO = @{
        Label = 'NVIDIA RTX IO (DirectStorage 1.4.0)'
        Folder = ''
        Signer = 'Microsoft Corporation'
        Archive = 'https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.directstorage/1.4.0/microsoft.direct3d.directstorage.1.4.0.nupkg'
        ArchiveSha256 = '0838E7F71B14ACFBD1AC7ECC5E943F6C95E4F4E679E8A67F8FF6E7C102414321'
        Files = @(
            (New-RuntimeFile 'dstorage.dll' '7F8D110FFF4AABA15BA50135DAF0584FAA098942DC24F5853ABFC66BD617E19D' 'native/bin/x64/dstorage.dll')
            (New-RuntimeFile 'dstoragecore.dll' '7A5D3C9B5DEE9AC9AC10AF6761F5BB46B498F57C45B87BFA50AAF95210490CD8' 'native/bin/x64/dstoragecore.dll')
            (New-RuntimeFile 'rtxio-license.txt' 'BB689ACFF3C600D66216DAB91DFCEC34016CB0B7DFFD7A19BD8B761DF7932803' 'LICENSE.txt')
            (New-RuntimeFile 'rtxio-notices.txt' 'F4FA68F4AC01BC7EC29C589FB819225F0C360F710EE53D6066C356F2B18CDD90' 'NOTICES.txt')
        )
    }
    AFTERMATH = @{
        Label = 'NVIDIA Nsight Aftermath SDK 2026.3'
        Folder = ''
        Signer = 'NVIDIA Corporation'
        Archive = 'https://developer.nvidia.com/downloads/assets/tools/secure/nsight-aftermath-sdk/2026_3_0/windows_x64/NVIDIA_Nsight_Aftermath_SDK_2026.3.0.26197-windows_x64.zip'
        ArchiveSha256 = 'E38136A60110199559B7365D3EA4EC0CB5588DC2B0F593877D864E0299659A3F'
        Files = @(
            (New-RuntimeFile 'GFSDK_Aftermath_Lib.x64.dll' 'E119D214ECBC8ABBBE9F3DC4990A77B999E4FD268071E0A1145C25E487CC0DD7' 'lib/x64/GFSDK_Aftermath_Lib.x64.dll')
            (New-RuntimeFile 'aftermath-license.txt' '606B69FB994B63E2122711694CDE23A656BF861A8A27C2BAB42ACF5897230D4B' 'LICENSE')
        )
    }
    IGCL = @{
        Label = 'Intel Graphics Control Library (IGCL) & D3D12 Extensions'
        Folder = ''
        Archive = 'https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.620.2/microsoft.direct3d.d3d12.1.620.2.nupkg'
        ArchiveSha256 = '70489669C2BBEAF318B62D72B0AC3E753D521387BFC848C9763791C4E920BFCC'
        SystemFiles = @('ControlLib.dll')
        DriverName = 'Intel graphics'
        Files = @(
            (New-RuntimeFile 'D3D12/D3D12Core.dll' '70A6D47D335B4A15180544C01A35B84474522A369DC582D85FE057313A3AEAA0' 'build/native/bin/x64/D3D12Core.dll')
            (New-RuntimeFile 'D3D12/LICENSE.txt' 'C30B054818F141F016901BBB6260069BED3BDB0EE30BBAD52F389258EC1A50AF' 'LICENSE.txt')
        )
    }
    NVAPI = @{
        Label = 'NVAPI & D3D12 Ultimate Runtime Extensions'
        Folder = ''
        Archive = 'https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.620.2/microsoft.direct3d.d3d12.1.620.2.nupkg'
        ArchiveSha256 = '70489669C2BBEAF318B62D72B0AC3E753D521387BFC848C9763791C4E920BFCC'
        SystemFiles = @('nvapi64.dll')
        Files = @(
            (New-RuntimeFile 'D3D12/D3D12Core.dll' '70A6D47D335B4A15180544C01A35B84474522A369DC582D85FE057313A3AEAA0' 'build/native/bin/x64/D3D12Core.dll')
            (New-RuntimeFile 'D3D12/LICENSE.txt' 'C30B054818F141F016901BBB6260069BED3BDB0EE30BBAD52F389258EC1A50AF' 'LICENSE.txt')
        )
    }
}

function Get-VerificationError {
    param([string]$Path, [string]$Sha256, [string]$Signer)

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return 'file is missing' }
    # Windows PowerShell can lose Get-FileHash when PowerShell 7 modules take precedence.
    $sha = [Security.Cryptography.SHA256]::Create()
    $stream = $null
    try {
        $stream = [IO.File]::OpenRead($Path)
        $actual = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '')
    } finally {
        if ($stream) { $stream.Dispose() }
        $sha.Dispose()
    }
    if ($actual -ne $Sha256) { return "SHA-256 is $actual, expected $Sha256" }
    if ($Signer -and [IO.Path]::GetExtension($Path) -eq '.dll') {
        $signature = Get-AuthenticodeSignature -LiteralPath $Path
        if ($signature.Status -ne 'Valid' -or
            $signature.SignerCertificate.Subject -notmatch ('^CN=' + [regex]::Escape($Signer) + '(,|$)')) {
            return "expected a valid Authenticode signature from $Signer (status: $($signature.Status))"
        }
    }
}

function Save-UpstreamFile {
    param([string]$Uri, [string]$Path)

    if ($curl) {
        & $curl.Source --location --fail --silent --show-error --retry 2 --proto '=https' --proto-redir '=https' --output $Path $Uri
        if ($LASTEXITCODE -ne 0) { throw "Download failed for '$Uri' (curl exit $LASTEXITCODE)." }
    } else {
        Invoke-WebRequest -Uri $Uri -OutFile $Path -UseBasicParsing
    }
}

# Adapted from NotAkshaltz's #1439 for #1434. Native -File passes comma lists
# as one string. Validate the entire selection before checking any files.
$selected = @()
if (-not $Components.Count) { throw 'Specify at least one component.' }
foreach ($token in ($Components -split ',')) {
    $name = $token.Trim()
    if (-not $name) { throw 'Empty component name in -Components.' }
    if (-not $runtimes.ContainsKey($name)) {
        throw "Unknown component '$name'. Choose from: $(($runtimes.Keys | Sort-Object) -join ', ')."
    }
    if ($selected -notcontains $name) { $selected += $name }
}

if (-not $PSBoundParameters.ContainsKey('Destination')) {
    $Destination = Join-Path $PSScriptRoot '..'
} elseif ([string]::IsNullOrWhiteSpace($Destination)) {
    throw 'Specify a non-empty destination or omit -Destination to use the package directory.'
}
$Destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
# PATH can hold more than one curl.exe (Windows' own and Git's): take the first.
$curl = Get-Command curl.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
$previousTls = [Net.ServicePointManager]::SecurityProtocol
try {
    [Net.ServicePointManager]::SecurityProtocol = $previousTls -bor [Net.SecurityProtocolType]::Tls12
    if ($PSVersionTable.PSEdition -eq 'Desktop') {
        # Use this host's Authenticode cmdlet even when PSModulePath lists PowerShell 7 first.
        Import-Module (Join-Path $PSHOME 'Modules\Microsoft.PowerShell.Security\Microsoft.PowerShell.Security.psd1')
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    foreach ($component in $selected) {
        $runtime = $runtimes[$component]
        if ($runtime.SystemFiles) {
            foreach ($name in $runtime.SystemFiles) {
                $systemFile = Join-Path (Join-Path $env:SystemRoot 'System32') $name
                if (-not (Test-Path -LiteralPath $systemFile -PathType Leaf)) {
                    $driver = if ($runtime.DriverName) { $runtime.DriverName } else { 'NVIDIA' }
                    throw "$name is provided by the $driver driver. Install or update the $driver driver first."
                }
            }
        }
        $folder = if ($runtime.Folder) { Join-Path $Destination $runtime.Folder } else { $Destination }
        $missing = @($runtime.Files | Where-Object {
            Get-VerificationError (Join-Path $folder $_.Name) $_.Sha256 $runtime.Signer
        })
        if ($missing.Count -eq 0) {
            Write-Host "$($runtime.Label) is already verified in '$folder'."
            continue
        }
        if (-not $PSCmdlet.ShouldProcess($folder, "Download and verify $($runtime.Label)")) { continue }

        $tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).Path
        $stage = Join-Path $tempRoot ('larp-runtimes-' + [guid]::NewGuid().ToString('N'))
        $zip = $null
        try {
            New-Item -ItemType Directory -Path $stage | Out-Null
            Write-Host "Downloading $($runtime.Label)..."
            if ($runtime.Archive) {
                $archive = Join-Path $stage 'archive.part'
                Save-UpstreamFile $runtime.Archive $archive
                $problem = Get-VerificationError $archive $runtime.ArchiveSha256
                if ($problem) { throw "$($runtime.Label) archive failed verification: $problem." }
                $zip = [IO.Compression.ZipFile]::OpenRead($archive)
            }

            foreach ($file in $missing) {
                $stagedFile = Join-Path $stage $file.Name
                [IO.Directory]::CreateDirectory((Split-Path -Parent $stagedFile)) | Out-Null
                if ($zip) {
                    $entry = $zip.GetEntry($file.Source)
                    if (-not $entry) { throw "The archive does not contain '$($file.Source)'." }
                    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $stagedFile)
                } else {
                    Save-UpstreamFile "$($runtime.Base)/$($file.Source)" $stagedFile
                }
                $problem = Get-VerificationError $stagedFile $file.Sha256 $runtime.Signer
                if ($problem) { throw "$($file.Name) failed verification: $problem." }
            }

            foreach ($file in $missing) {
                $target = Join-Path $folder $file.Name
                [IO.Directory]::CreateDirectory((Split-Path -Parent $target)) | Out-Null
                $part = "$target.$([guid]::NewGuid().ToString('N')).part"
                try {
                    [IO.File]::Copy((Join-Path $stage $file.Name), $part)
                    if ([IO.File]::Exists($target)) {
                        [IO.File]::Replace($part, $target, [NullString]::Value)
                    } else {
                        [IO.File]::Move($part, $target)
                    }
                } finally {
                    [IO.File]::Delete($part)
                }
            }
            Write-Host "Verified runtime files are in '$folder'."
        } finally {
            if ($zip) { $zip.Dispose() }
            if ([IO.Directory]::Exists($stage)) {
                $resolvedStage = (Resolve-Path -LiteralPath $stage).Path
                $resolvedParent = Split-Path -Parent $resolvedStage
                $separator = [IO.Path]::DirectorySeparatorChar
                if ($resolvedStage -eq $stage -and $resolvedParent.TrimEnd($separator) -eq $tempRoot.TrimEnd($separator)) {
                    Remove-Item -LiteralPath $resolvedStage -Recurse -Force -Confirm:$false
                }
            }
        }
    }
} finally {
    [Net.ServicePointManager]::SecurityProtocol = $previousTls
}
