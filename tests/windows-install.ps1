#requires -Version 5.1
# Run using Windows PowerShell. -AppPath additionally validates an actual Google installation.
param([string]$AppPath)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ([Environment]::OSVersion.Platform -ne 'Win32NT') { throw '此集成测试需要 Windows。' }

function Assert-True([bool]$Condition,[string]$Message) {
    if (!$Condition) { throw $Message }
}
function Assert-Rejected([scriptblock]$Operation,[string]$Expected) {
    try { & $Operation } catch {
        if ($_.Exception.Message -notlike ("*" + $Expected + "*")) { throw }
        return
    }
    throw "预期操作应被拦截：$Expected"
}

$testDir = Join-Path ([IO.Path]::GetTempPath()) ('TALOS 测试 ' + [guid]::NewGuid())
$local = Join-Path $testDir 'Local'
$programs = Join-Path $testDir 'Start Menu'
$scripts = Join-Path $testDir 'scripts'
$src = Join-Path $testDir 'src'
$appDir = Join-Path $testDir 'Antigravity'
$resources = Join-Path $appDir 'resources'
foreach ($dir in @($local,$programs,$scripts,$src,$resources)) { $null = [IO.Directory]::CreateDirectory($dir) }
$root = Join-Path $local 'talos-antigravity-workbench'
$runtime = Join-Path $root 'runtime'
$linkPath = Join-Path $programs 'TALOS Antigravity Workbench.lnk'
$entry = Join-Path $scripts 'windows.ps1'
$fixture = [IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\scripts\windows.ps1'))
# Redirect only the two shell folders in the isolated copy. Production exposes no test override.
foreach ($pair in @(@("'LocalApplicationData'",$local), @("'Programs','DoNotVerify'",$programs))) {
    $needle = "[Environment]::GetFolderPath($($pair[0]))"
    Assert-True ($fixture.Contains($needle)) ("Missing folder lookup: " + $pair[0])
    $fixture = $fixture.Replace($needle, ("'" + $pair[1].Replace("'","''") + "'"))
}
# Isolate the mutex as well, so the real installation can remain open.
$fixture = $fixture.Replace('"Global\" + $product', '"Local\test-' + [guid]::NewGuid() + '-" + $product')
[IO.File]::WriteAllText($entry,$fixture,[Text.UTF8Encoding]::new($true))
foreach ($name in @('windows-shortcut.cs','LICENSE','BRAND-ICONS-LICENSE')) {
    [IO.File]::Copy((Join-Path $PSScriptRoot "..\src\$name"),(Join-Path $src $name))
}
# This child checks the launcher's forwarded arguments. The release CI runs the real Rust executable.
$arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
$target = if ($arch -eq 'ARM64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$binDir = Join-Path $testDir "bin\$target"
$null = [IO.Directory]::CreateDirectory($binDir)
$env:TALOS_AGW_TEST_APP = Join-Path $appDir 'Antigravity.exe'
$env:TALOS_AGW_TEST_RUNTIME = $runtime
$env:TALOS_AGW_TEST_LOCAL = $local
Add-Type -OutputAssembly (Join-Path $binDir 'talos-agw.exe') -OutputType ConsoleApplication -TypeDefinition @'
using System;
public class ForwardedArguments {
    public static int Main(string[] args) {
        return args.Length == 5 && args[0] == "run" && args[1] == "--app" &&
            args[2] == Environment.GetEnvironmentVariable("TALOS_AGW_TEST_APP") &&
            args[3] == "--runtime" && args[4] == Environment.GetEnvironmentVariable("TALOS_AGW_TEST_RUNTIME") &&
            Environment.GetEnvironmentVariable("LOCALAPPDATA") == Environment.GetEnvironmentVariable("TALOS_AGW_TEST_LOCAL") ? 0 : 7;
    }
}
'@

if ($AppPath) {
    & $entry Install -AppPath $AppPath -DryRun
    Assert-True (!(Test-Path $root)) '真实签名检查的 DryRun 不可落盘。'
}
# A PE fixture provides real version metadata. Only the verification responses are simulated.
$exe = Join-Path $appDir 'Antigravity.exe'
Add-Type -OutputAssembly $exe -OutputType ConsoleApplication -TypeDefinition @'
using System.Reflection;
[assembly: AssemblyProduct("Antigravity")]
[assembly: AssemblyVersion("2.37.0.0")]
[assembly: AssemblyFileVersion("2.37.0.0")]
public class DesktopFixture { public static void Main() { System.Threading.Thread.Sleep(1800); } }
'@
[IO.File]::WriteAllText((Join-Path $resources 'app.asar'),'fixture')
$env:TALOS_AGW_TEST_STATUS = 'Valid'
$env:TALOS_AGW_TEST_SIGNER = 'Google LLC'
$env:TALOS_AGW_TEST_EXE_HASH = '924dd2271ef753c736c416b0d33ad3a179f7fc995511ffbf4b658b7db9258cfb'
$env:TALOS_AGW_TEST_ASAR_HASH = '7781b2aa00300902a2a3e2e5f6722eedc32216c290f426b47b767c7ce8c08e5f'
function Get-AuthenticodeSignature([string]$LiteralPath) {
    $cert = [pscustomobject]@{}
    $cert | Add-Member -MemberType ScriptMethod -Name GetNameInfo -Value { return $env:TALOS_AGW_TEST_SIGNER }
    return [pscustomobject]@{Status=$env:TALOS_AGW_TEST_STATUS; SignerCertificate=$cert}
}
function Get-FileHash([string]$LiteralPath,[string]$Algorithm) {
    Assert-True ($Algorithm -eq 'SHA256') '必须校验 SHA256'
    if ([IO.Path]::GetFileName($LiteralPath) -eq 'Antigravity.exe') { return @{Hash=$env:TALOS_AGW_TEST_EXE_HASH} }
    if ([IO.Path]::GetFileName($LiteralPath) -eq 'app.asar') { return @{Hash=$env:TALOS_AGW_TEST_ASAR_HASH} }
    throw "意外哈希目标 $LiteralPath"
}
& $entry VerifyApp -AppPath $exe
& $entry Install -AppPath $exe -DryRun
Assert-True (!(Test-Path $root)) 'DryRun 不可创建产品目录。'
$env:TALOS_AGW_TEST_SIGNER = 'Unrelated Publisher'
Assert-Rejected { & $entry Install -AppPath $exe -DryRun } 'Authenticode'
Assert-Rejected { & $entry VerifyApp -AppPath $exe } 'Authenticode'
$env:TALOS_AGW_TEST_STATUS = 'HashMismatch'
Assert-Rejected { & $entry Install -AppPath $exe -DryRun } 'Authenticode'
$env:TALOS_AGW_TEST_STATUS = 'NotSigned'
& $entry Install -AppPath $exe -DryRun
$goodAsar = $env:TALOS_AGW_TEST_ASAR_HASH
$env:TALOS_AGW_TEST_ASAR_HASH = 'BAD'
Assert-Rejected { & $entry Install -AppPath $exe -DryRun } '尚未登记'
$env:TALOS_AGW_TEST_ASAR_HASH = $goodAsar
$goodExe = $env:TALOS_AGW_TEST_EXE_HASH
$env:TALOS_AGW_TEST_EXE_HASH = 'c4c303e5f2757422907d35a16547f52352bbd32248808a9c72d7dfbea9c15d0b'
& $entry Install -AppPath $exe -DryRun
$env:TALOS_AGW_TEST_EXE_HASH = 'BAD'
Assert-Rejected { & $entry Install -AppPath $exe -DryRun } '尚未登记'
$env:TALOS_AGW_TEST_EXE_HASH = $goodExe

$null = [IO.Directory]::CreateDirectory($root)
Assert-Rejected { & $entry Install -AppPath $exe } ''
[IO.Directory]::Move($root,(Join-Path $testDir 'foreign-root'))
& $entry Install -AppPath $exe
Assert-True (Test-Path $linkPath) '未创建开始菜单入口。'
$owned = [Talos.Workbench.WindowsShortcut]::Read($linkPath)
$expectedTarget = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
$expectedArgs = '-NoLogo -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "' + (Join-Path $runtime 'windows.ps1') + '" Launch -FromShortcut'
Assert-True ($owned.TargetPath -ieq $expectedTarget -and $owned.Arguments -ceq $expectedArgs) '快捷方式的目标或中文启动参数失真。'
Assert-True ($owned.WorkingDirectory -ieq $root -and $owned.IconPath -ieq $exe) '快捷方式的中文工作目录或图标路径失真。'
Assert-True ($owned.Description -ceq 'talos-antigravity-workbench') '快捷方式归属描述错误。'
Assert-True (Test-Path -LiteralPath (Join-Path $runtime 'windows-shortcut.cs')) '部署缺少快捷方式组件。'
Assert-True (Test-Path -LiteralPath (Join-Path $runtime 'talos-agw.exe')) '部署缺少原生运行时。'
Assert-True (@(Get-ChildItem -LiteralPath $runtime -Filter '*.cjs').Count -eq 0) '安装目录不应包含 Node 运行时脚本。'
$override = Join-Path $root 'user\custom.css'
[IO.File]::WriteAllText($override,'keep')
& $entry Launch
$env:TALOS_AGW_TEST_ASAR_HASH = 'BAD'
Assert-Rejected { & $entry Launch -DryRun } '尚未登记'
$env:TALOS_AGW_TEST_ASAR_HASH = $goodAsar

$unknown = Join-Path $runtime 'keep.txt'
[IO.File]::WriteAllText($unknown,'foreign')
Assert-Rejected { & $entry Uninstall } '未托管'
Assert-True (Test-Path $unknown) '未托管数据不可移除。'
[IO.File]::Move($unknown,(Join-Path $testDir 'keep.txt'))
$oldContents = [IO.File]::ReadAllText((Join-Path $runtime 'LICENSE'))
[IO.File]::AppendAllText((Join-Path $src 'LICENSE'), "`n// update test")
# A read-only shared handle prevents Replace from publishing the new shortcut after runtime swap.
$held = [IO.File]::Open($linkPath,'Open','Read','Read')
try { Assert-Rejected { & $entry Install -AppPath $exe } 'Replace' } finally { $held.Dispose() }
Assert-True ([IO.File]::ReadAllText((Join-Path $runtime 'LICENSE')) -ceq $oldContents) '更新失败后应恢复旧版本。'
& $entry Install -AppPath $exe
& $entry Install -AppPath $exe
Assert-True ([IO.File]::ReadAllText((Join-Path $runtime 'LICENSE')) -cne $oldContents) '未成功更新运行时。'

$ownedLink = Join-Path $testDir 'owned.lnk'
[IO.File]::Move($linkPath,$ownedLink)
$foreignTarget = $exe
[Talos.Workbench.WindowsShortcut]::Save($linkPath,$foreignTarget,'其他参数',$testDir,$exe,'其他快捷方式')
Assert-Rejected { & $entry Install -AppPath $exe } '其他同名快捷方式'
Assert-Rejected { & $entry Uninstall } '其他同名快捷方式'
[IO.File]::Move($linkPath,(Join-Path $testDir 'foreign.lnk'))
[IO.File]::Move($ownedLink,$linkPath)
$running = Start-Process -FilePath $exe -PassThru
try { Assert-Rejected { & $entry Launch -DryRun } 'Antigravity 已在运行' } finally { $running.WaitForExit() }
& $entry Uninstall -DryRun
Assert-True (Test-Path $runtime) 'DryRun 不可卸载运行时。'
& $entry Uninstall
& $entry Uninstall
Assert-True (!(Test-Path $runtime) -and !(Test-Path $linkPath)) '卸载后仍有托管运行时或快捷方式。'
Assert-True ([IO.File]::ReadAllText($override) -ceq 'keep') '用户文件未保留。'
Write-Output "Windows 安装、启动、升级回滚及卸载测试通过。临时测试定位：$testDir"
