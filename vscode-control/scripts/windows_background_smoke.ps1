param(
    [string]$Vsix,
    [string]$HostExtension,
    [string]$HostRollback,
    [string]$NodeExecutable
)
$ErrorActionPreference = 'Stop'
$repository = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
if (-not $Vsix) {
    $version = (Get-Content -LiteralPath (Join-Path $repository 'vscode-control\package.json') -Raw | ConvertFrom-Json).version
    $Vsix = Join-Path $repository ('.local\submission\codex-decision-' + $version + '.vsix')
}
$Vsix = [IO.Path]::GetFullPath($Vsix)
if (-not $HostExtension) {
    $HostExtension = & code.cmd --locate-extension openai.chatgpt
    if ($LASTEXITCODE -ne 0 -or -not $HostExtension) { throw 'Pass the installed Codex extension directory with -HostExtension.' }
}
$HostExtension = [IO.Path]::GetFullPath($HostExtension)
$report = $null
$runId = [Guid]::NewGuid().ToString('N')
$taskRoot = $null
$process = $null
$stopped = $true
$originalTemp = $env:TEMP
$originalTmp = $env:TMP
$utf8 = [Text.UTF8Encoding]::new($false)
function Assert-PlainPath([string]$Filename) {
    $current = [IO.Path]::GetFullPath($Filename)
    while ($current) {
        if (((Get-Item -LiteralPath $current -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Linked smoke input or temporary path.' }
        $current = [IO.Path]::GetDirectoryName($current)
    }
}
function Remove-BackgroundFixture([string]$Root, [string]$TemporaryRoot, [string]$Id) {
    Assert-PlainPath $Root
    $resolved = (Resolve-Path -LiteralPath $Root -ErrorAction Stop).ProviderPath
    if ($Id -notmatch '^[a-f0-9]{32}$' -or [IO.Path]::GetPathRoot($resolved) -ieq 'D:\' -or
        $resolved -ine (Join-Path $TemporaryRoot ("decision-background-" + $Id))) {
        throw 'Unexpected background cleanup target.'
    }
    $marker = Join-Path $resolved 'owner.json'
    Assert-PlainPath $marker
    $owner = Get-Content -LiteralPath $marker -Raw | ConvertFrom-Json
    if ($owner.runId -cne $Id -or $owner.purpose -cne 'Codex Decision background package smoke') {
        throw 'Background fixture ownership changed.'
    }
    # Inspect the complete private fixture before removing anything. Keep the marker until last.
    $directories = [Collections.Generic.List[string]]::new()
    $files = [Collections.Generic.List[string]]::new()
    $directories.Add($resolved)
    for ($i = 0; $i -lt $directories.Count; $i++) {
        foreach ($entry in Get-ChildItem -LiteralPath $directories[$i] -Force -ErrorAction Stop) {
            if (-not $entry.FullName.StartsWith($resolved + '\', [StringComparison]::OrdinalIgnoreCase) -or
                $entry.LinkType -or ($entry.Attributes -band [IO.FileAttributes]'ReparsePoint,ReadOnly,System')) {
                throw 'Unrecognized, linked or protected background fixture entry.'
            }
            if ($entry.FullName -ieq $marker) { continue }
            if ($i -eq 0 -and (-not $entry.PSIsContainer -or $entry.Name -notin @('home','codex','local-state','host','package'))) {
                throw 'Background fixture contents changed.'
            }
            if ($entry.PSIsContainer) { $directories.Add($entry.FullName) }
            else { $files.Add($entry.FullName) }
        }
    }
    foreach ($file in $files) { Remove-Item -LiteralPath $file -ErrorAction Stop }
    $directories.Reverse()
    foreach ($directory in $directories) {
        if ($directory -ieq $resolved) { Remove-Item -LiteralPath $marker -ErrorAction Stop }
        if (Get-ChildItem -LiteralPath $directory -Force -ErrorAction Stop) { throw 'Background directory is not empty.' }
        Remove-Item -LiteralPath $directory -ErrorAction Stop
    }
    if (Test-Path -LiteralPath $resolved) { throw 'Background fixture cleanup incomplete.' }
}
try {
    if (-not $NodeExecutable) { $NodeExecutable = (Get-Command node.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source }
    # Resolve shims such as Volta before the runner receives its isolated profile.
    $nodeProbe = [Diagnostics.ProcessStartInfo]::new()
    $nodeProbe.FileName = $NodeExecutable
    $nodeProbe.UseShellExecute = $false
    $nodeProbe.CreateNoWindow = $true
    $nodeProbe.RedirectStandardOutput = $true
    $nodeProbe.RedirectStandardError = $true
    $nodeProbe.ArgumentList.Add('-p')
    $nodeProbe.ArgumentList.Add('JSON.stringify(process.execPath)')
    $nodeProbeProcess = [Diagnostics.Process]::Start($nodeProbe)
    $nodeProbeOutput = $nodeProbeProcess.StandardOutput.ReadToEndAsync()
    $nodeProbeError = $nodeProbeProcess.StandardError.ReadToEndAsync()
    if (-not $nodeProbeProcess.WaitForExit(15000)) {
        $nodeProbeProcess.Kill($true)
        $nodeProbeProcess.WaitForExit()
        throw 'Native Node executable discovery timed out.'
    }
    $nodeProbeError.GetAwaiter().GetResult() | Out-Null
    if ($nodeProbeProcess.ExitCode -ne 0) { throw 'Native Node executable discovery failed.' }
    try { $resolvedNode = $nodeProbeOutput.GetAwaiter().GetResult() | ConvertFrom-Json }
    catch { throw 'Native Node executable discovery returned invalid metadata.' }
    if ($resolvedNode -isnot [string] -or -not [IO.Path]::IsPathFullyQualified($resolvedNode)) { throw 'Native Node executable discovery returned an invalid path.' }
    $NodeExecutable = $resolvedNode
    # Rust cannot canonicalize this workstation's R: RAM drive. Change only this
    # process's temporary environment, then resolve the Windows temporary API.
    $nativeTemp = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Temp'
    if (-not (Test-Path -LiteralPath $nativeTemp -PathType Container)) { throw 'Native user-local temporary directory is missing.' }
    Assert-PlainPath $nativeTemp
    $env:TEMP = $nativeTemp
    $env:TMP = $nativeTemp
    $temporary = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
    if ([IO.Path]::GetPathRoot($temporary) -ieq 'D:\') { throw 'Background smoke temporary root must remain off D:.' }
    foreach ($filename in @($Vsix, $NodeExecutable, (Join-Path $HostExtension 'package.json'))) {
        Assert-PlainPath $filename
        if (-not (Test-Path -LiteralPath $filename -PathType Leaf)) { throw 'Background smoke input is missing.' }
    }
    $hostVersion = (Get-Content -LiteralPath (Join-Path $HostExtension 'package.json') -Raw | ConvertFrom-Json).version
    if ($hostVersion -notin @('26.1007.21434', '26.1021.22027', '26.51021.22027', '26.1111.21308', '26.1117.31558', '26.1123.101703', '26.1209.32027', '26.1215.22330', '26.1215.41732', '26.1215.61830', '26.1218.51550')) { throw 'Background smoke requires a reviewed Codex host.' }
    $report = Join-Path $repository ('.local\quality\windows-background-smoke-' + $hostVersion + '.json')
    if (-not $HostRollback) { $HostRollback = Join-Path $env:LOCALAPPDATA ('Codex\codex-decision\rollback\' + $hostVersion) }
    $taskRoot = Join-Path $temporary ('decision-background-' + $runId)
    New-Item -ItemType Directory -Path $taskRoot -ErrorAction Stop | Out-Null
    [IO.File]::WriteAllText((Join-Path $taskRoot 'owner.json'), (@{ runId = $runId; purpose = 'Codex Decision background package smoke' } | ConvertTo-Json), $utf8)
    $fixtureHome = Join-Path $taskRoot 'home'
    $codexHome = Join-Path $taskRoot 'codex'
    $localState = Join-Path $taskRoot 'local-state'
    $hostCopy = Join-Path $taskRoot 'host'
    New-Item -ItemType Directory -Path $fixtureHome, $codexHome, $localState, $hostCopy -Force | Out-Null
    $originalHashes = @{
        'out\extension.js' = 'a9cc6736cd2c2d22f6cf43fc5763d5f8a873e4f741f522b44a600b1926f4e627';
        'webview\assets\chunk-KS7C4IRE-c36c021bd659.js' = '10eb7db01b2e65ba9f977a219dfee663fb9ac23fd3dde7c127d0269202ea10e9'
    }
    if ($hostVersion -eq '26.1209.32027') {
        $originalHashes = @{
            'out\extension.js' = '7bc09b5214230a0f601a08e2eadc4bf3c1a1dbd4ee581a34d59a6080cc9fb485'
            'webview\index.html' = 'bc525c37762fe41f7b995f5f762359b1e5f648abf2d0869b9fa73592b32142bb'
            'webview\assets\async\545142.39c740fd11.js' = 'e269ab7714821767dcd851f58133978a4c19d094b29dccfddfde71627a0bd2ee'
            'webview\assets\async\253394.e0dea74ef9.js' = '15995b67e7c306ebc53353d99a14511a95db5dce4a788f4992fc471cf9d38a4d'
        }
    } elseif ($hostVersion -eq '26.1215.22330') {
        $originalHashes = @{
            'out\extension.js' = '6359e39053a1a6973c0dd8dda7113ef8346b7418cb688187efb0d303363697c9'
            'webview\index.html' = '28b547a9020ac6dd6f5384409626662599169ef866d4a38aa924d1d90a572238'
            'webview\assets\async\381003.37239bdf01.js' = 'cefe37bca1b94564fb640f4526d3e7c1d6350a083eb74c3979bc3b6859df68f6'
            'webview\assets\async\261412.ccc8692b54.js' = 'a93053ed9a14f04e45b03cdd5206bfd789dba136493badda0bbe7cf2fc3f39bc'
        }
    } elseif ($hostVersion -in @('26.1215.41732', '26.1215.61830')) {
        $originalHashes = @{
            'out\extension.js' = '6359e39053a1a6973c0dd8dda7113ef8346b7418cb688187efb0d303363697c9'
            'webview\index.html' = if ($hostVersion -eq '26.1215.41732') {
                'a758fd4af7c92a0def62546200728b041612ca0f4ff4d2b92cb2ccc9ed09db55'
            } else {
                '522feb8469f35361d94fe6e4d497aef43d6afa27a885bc655deff204f345ee74'
            }
            'webview\assets\async\381003.62a084d197.js' = 'fc07d329fe4d316da02b28661f7cc463bc265bf07ffda571c2b3cd62a85c715f'
            'webview\assets\async\261412.ccc8692b54.js' = 'a93053ed9a14f04e45b03cdd5206bfd789dba136493badda0bbe7cf2fc3f39bc'
        }
    } elseif ($hostVersion -eq '26.1218.51550') {
        $originalHashes = @{
            'out\extension.js' = '6b104133e2973c7d016cdad5df10169ff5e25090bdd56e56fe46e06398d6c55f'
            'webview\index.html' = 'fb9c728eed0993c8d54b928c4b7b775730d5a1d2e7f2d53380b66e1eae979339'
            'webview\assets\async\386956.30903eecfd.js' = '3c69610c810f9ca15696f359fd444f25ca38cba2d229ac74008e197749084081'
            'webview\assets\async\261412.a4f318dafb.js' = 'f2aa39476bf15e6a1bbde8be7cb67a0740c3d0fb9c54edc8b08d6addd1c5c333'
        }
    } elseif ($hostVersion -eq '26.1123.101703') {
        $originalHashes = @{
            'out\extension.js' = 'c679ff4004db7b7f6c0bfc6a8323d73e6367255855d68b50219b27e0d0489d1c';
            'webview\index.html' = '3c38bea43aa05ac58fbe51eba4d37c53c23b3d064c6d91142bae5faabd2ccac1';
            'webview\assets\app-initial-65c3bdb8e3fb.js' = '6e27de7e7a8e871debbc2adbdd83d18816ab8873b395120295458deb1ca0a19f';
            'webview\assets\app-initial-9a3ff6b52264.js' = '66dfafc0a794dfd5e80df7a8d6a20d6cbe861b051b99029c35d0d3575a63a11a'
        }
    } elseif ($hostVersion -eq '26.1117.31558') {
        $originalHashes = @{
            'out\extension.js' = '5ca585366d43ce982a2782424a5508d44ef713bf9176631ce5914ae2a1a0b347';
            'webview\index.html' = 'e01c8d7fc77a383621687b53041b24ea8081a3b6887a6e43ac687ad0fdc9e683';
            'webview\assets\app-initial-b186ce0fe373.js' = '466ac02169c0e70deefcb6a65ebfcdb2ac1bb670f9ef66cf1b59e9194d2d72e9';
            'webview\assets\app-initial-9b030145acd1.js' = 'a61bbbae6c0f2a2cb132f6c14b46df432f15afe77bef6a2a923fd2c6c98324fa'
        }
    } elseif ($hostVersion -eq '26.1111.21308') {
        $originalHashes = @{
            'out\extension.js' = 'aa93a1b5aaa79746f3b583133355c659a0f059ff98d1956adf9da0e4afbcf817';
            'webview\index.html' = '51939fecadbc6d852d35760534f7b189c5c47e0ddf535842015988afe7c5ff70';
            'webview\assets\app-initial-4f253310bfcc.js' = 'd194a520632b7272edb4e67acc25f0ffa31662b20a99919ccebba09299320fb3';
            'webview\assets\app-initial-2d019a54be8b.js' = '12dd47f0bd9b7ef49bfba7212a03a37178077124b92bd17a9713c27f01e5cd66'
        }
    } elseif ($hostVersion -eq '26.1007.21434') {
        $originalHashes = @{
            'out\extension.js' = 'a8069de80c8f8141481d033f94c3a95e1b59f399143cb2554d3f68469dfbe5b8';
            'webview\index.html' = '0b6cd1d77fb1c374db06014ce82c829f5a58009d007188b1e742b34113d2db1f';
            'webview\assets\app-initial-c014f9ee4429.js' = 'aabbfa7c366706365a239b090ca1c657b6a0213d7287e54ef0a32d1b2e5ff6a0';
            'webview\assets\app-initial-97d3534ad35f.js' = '47e9e488122cf37a6564ed57d11f499d9ac062b2e49db729091fe3c163a64b49'
        }
    } elseif ($hostVersion -eq '26.51021.22027') {
        $originalHashes['webview\index.html'] = 'a78f01df941157dbbfda76f333cd83472ba11c4820a46a377e9dad32b7a39670'
        $originalHashes['webview\assets\use-plugins-52fc2bccd2b9.js'] = '2202f37925f74f3a815c6a8eb00b3333fdf67308a4294c9131cb95d7c0d06d9c'
    } else {
        $originalHashes['webview\index.html'] = 'd542fed64423f56c08a20554c842f7bc247642a718d7a8d797ee66de6959e9b1'
        $originalHashes['webview\assets\use-plugins-74ac3ed173d4.js'] = '117ca73a5317c5707f4038f535312f98a2a65a30668cff886f5a740167b6796c'
    }
    foreach ($relative in $originalHashes.Keys) {
        $source = Join-Path $HostExtension $relative
        Assert-PlainPath $source
        if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ine $originalHashes[$relative]) {
            $source = Join-Path $HostRollback $relative
            Assert-PlainPath $source
            if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ine $originalHashes[$relative]) { throw 'Pinned host and rollback original hashes do not match.' }
        }
        $target = Join-Path $hostCopy $relative
        New-Item -ItemType Directory -Path ([IO.Path]::GetDirectoryName($target)) -Force | Out-Null
        Copy-Item -LiteralPath $source -Destination $target
    }
    Copy-Item -LiteralPath (Join-Path $HostExtension 'package.json') -Destination (Join-Path $hostCopy 'package.json')
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($Vsix, (Join-Path $taskRoot 'package'))
    $control = Join-Path $taskRoot 'package\extension'
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $NodeExecutable
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($argument in @((Join-Path $PSScriptRoot 'windows_background_smoke.cjs'), $taskRoot, $control, $hostCopy,
        (Join-Path $HostExtension 'bin\windows-x86_64\codex.exe'), $report)) { $start.ArgumentList.Add($argument) }
    foreach ($name in @('ELECTRON_RUN_AS_NODE', 'OPENAI_API_KEY', 'JEV_API_KEY', 'CODEX_DECISION_DATA_DIRECTORY', 'WSLENV')) { $start.Environment.Remove($name) | Out-Null }
    $start.Environment['USERPROFILE'] = $fixtureHome
    $start.Environment['LOCALAPPDATA'] = $localState
    $start.Environment['CODEX_HOME'] = $codexHome
    $start.Environment['GIT_ALLOW_PROTOCOL'] = 'file'
    $start.Environment['DECISION_BACKGROUND_PACKAGE_SHA256'] = (Get-FileHash -LiteralPath $Vsix -Algorithm SHA256).Hash.ToLower()
    $start.Environment['DECISION_BACKGROUND_RUN_ID'] = $runId
    New-Item -ItemType Directory -Path ([IO.Path]::GetDirectoryName($report)) -Force | Out-Null
    $process = [Diagnostics.Process]::Start($start)
    $stopped = $false
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    if (-not $process.WaitForExit(180000)) { throw 'Background smoke timed out.' }
    $stopped = $true
    $stdout.GetAwaiter().GetResult() | Out-Null
    $stderr.GetAwaiter().GetResult() | Out-Null
    if (-not (Test-Path -LiteralPath $report -PathType Leaf)) { throw ('Background runner exited before writing this run''s report (exit ' + $process.ExitCode + ').') }
    $result = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
    if ($result.runId -ne $runId) { throw ('Background runner exited before writing this run''s report (exit ' + $process.ExitCode + ').') }
    if ($process.ExitCode -ne 0 -or -not $result.ok) {
        $detail = if ($result.error) { $result.error } else { 'runner failed without a diagnostic' }
        throw ('Background smoke failed: ' + $detail)
    }
    Get-Content -LiteralPath $report -Raw
} finally {
    try {
        if (-not $stopped -and $process -and -not $process.HasExited) {
            & taskkill.exe /PID $process.Id /T /F | Out-Null
            $stopped = $process.WaitForExit(10000)
        }
        if ($stopped -and $taskRoot -and (Test-Path -LiteralPath $taskRoot -PathType Container)) {
            Remove-BackgroundFixture -Root $taskRoot -TemporaryRoot $temporary -Id $runId
        }
    } finally { $env:TEMP = $originalTemp; $env:TMP = $originalTmp }
}
