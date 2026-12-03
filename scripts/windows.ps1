#requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Position=0)][ValidateSet('Install','Launch','Uninstall','VerifyApp')][string]$Action = 'Install',
    [string]$AppPath,
    [switch]$DryRun,
    [switch]$FromShortcut
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ([Environment]::OSVersion.Platform -ne 'Win32NT') { throw '此入口需要 Windows 10 或 11。' }

# 从 PowerShell 7 或 npm 启动时，PSModulePath 可能先列出其他版本的安全模块。
Import-Module (Join-Path $PSHOME 'Modules\Microsoft.PowerShell.Security\Microsoft.PowerShell.Security.psd1') -ErrorAction Stop

$product = 'talos-antigravity-workbench'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
$local = [Environment]::GetFolderPath('LocalApplicationData')
$root = Join-Path $local $product
$runtime = Join-Path $root 'runtime'
$marker = '.talos-agw-managed.json'
$managedRoot = Join-Path $root $marker
$programs = [Environment]::GetFolderPath('Programs','DoNotVerify')
$linkPath = Join-Path $programs 'TALOS Antigravity Workbench.lnk'
$powerShellExe = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
$launchArgs = '-NoLogo -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "' + (Join-Path $runtime 'windows.ps1') + '" Launch -FromShortcut'

function Get-PlainItem([string]$Path, [bool]$Directory) {
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction Stop
    if ($item.PSIsContainer -ne $Directory -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "路径类型错误或指向其他位置：$Path"
    }
    return $item
}

function Read-Managed([string]$Path) {
    $file = Get-PlainItem $Path $false
    $data = [IO.File]::ReadAllText($file.FullName) | ConvertFrom-Json
    if ($data.product -cne $product -or $data.schema -ne 1) { throw "无法识别归属清单：$Path" }
    return $data
}

function Assert-PrivateDirectory([string]$Path) {
    $dir = Get-PlainItem $Path $true
    $acl = Get-Acl -LiteralPath $dir.FullName
    $trusted = @($sid.Value, 'S-1-5-18', 'S-1-5-32-544')
    if ($acl.GetOwner([Security.Principal.SecurityIdentifier]).Value -notin $trusted) {
        throw "目录所有者异常：$Path"
    }
    foreach ($rule in $acl.GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier])) {
        if ($rule.AccessControlType -eq 'Allow' -and $rule.IdentityReference.Value -notin $trusted) {
            throw "该工作台目录允许其他账户访问：$Path"
        }
    }
}

function New-PrivateRoot {
    $acl = New-Object Security.AccessControl.DirectorySecurity
    $acl.SetOwner($sid)
    $acl.SetAccessRuleProtection($true,$false)
    foreach ($who in @($sid.Value, 'S-1-5-18', 'S-1-5-32-544')) {
        $id = [Security.Principal.SecurityIdentifier]::new($who)
        $rule = [Security.AccessControl.FileSystemAccessRule]::new($id,'FullControl','ContainerInherit, ObjectInherit','None','Allow')
        $acl.AddAccessRule($rule)
    }
    # Create at a fresh name with no existing data, then publish the marked directory together.
    $fresh = Join-Path $local ('.talos-agw-' + [guid]::NewGuid())
    $null = New-Item -ItemType Directory -Path $fresh
    Set-Acl -LiteralPath $fresh -AclObject $acl
    Assert-PrivateDirectory $fresh
    [IO.File]::WriteAllText((Join-Path $fresh $marker), (@{ product=$product; schema=1 } | ConvertTo-Json))
    [IO.Directory]::Move($fresh,$root)
}

function Get-OfficialApp([string]$Preferred) {
    if ($Preferred) {
        $candidate = (Get-Item -LiteralPath $Preferred).FullName
    } else {
        $bases = @((Join-Path $local 'Programs'), ${env:ProgramW6432}, $env:ProgramFiles)
        $candidate = $bases | Where-Object { $_ } | ForEach-Object { Join-Path $_ 'Antigravity\Antigravity.exe' } |
            Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
    }
    if (!$candidate) { throw '找不到 Google Antigravity 桌面应用。可通过 -AppPath 指定已安装的 Antigravity.exe。' }
    $exe = Get-PlainItem $candidate $false
    if ($exe.Name -ine 'Antigravity.exe' -or $exe.VersionInfo.ProductMajorPart -lt 2 -or $exe.VersionInfo.ProductName -notin @('Antigravity','Google Antigravity') -or
        !(Test-Path -LiteralPath (Join-Path $exe.DirectoryName 'resources\app.asar') -PathType Leaf)) {
        throw "请选择已安装的 Antigravity 桌面应用（Antigravity.exe）：$candidate"
    }
    $sig = Get-AuthenticodeSignature -LiteralPath $exe.FullName
    if ($sig.Status -eq 'Valid' -and $sig.SignerCertificate -and
        $sig.SignerCertificate.GetNameInfo([Security.Cryptography.X509Certificates.X509NameType]::SimpleName,$false) -ceq 'Google LLC') {
        return $exe.FullName
    }
    if ($sig.Status -ne 'NotSigned') { throw "Antigravity.exe 未通过 Google LLC 的 Authenticode 签名验证：$candidate" }

    # Google 的部分已签名安装程序包含未单独签名的桌面 EXE；仅接受同一官方包的一对文件。
    # 2026-12-03 按 Google LLC 安装包的 Authenticode 签发链、时间戳与吊销状态校验后提取。
    # 2.37.0 x64 安装程序 SHA-256：0c39c2d75357323b744a3a1d3776c25155875bd591f81918d47f7d7f644ba849
    # 2.37.0 ARM64 安装程序 SHA-256：506b3185b26f133228ed9dff6711af73d118881682410ce41b73aa9fdf3e045f
    $releasePairs = @{
        'c4c303e5f2757422907d35a16547f52352bbd32248808a9c72d7dfbea9c15d0b' = '7781b2aa00300902a2a3e2e5f6722eedc32216c290f426b47b767c7ce8c08e5f'
        '924dd2271ef753c736c416b0d33ad3a179f7fc995511ffbf4b658b7db9258cfb' = '7781b2aa00300902a2a3e2e5f6722eedc32216c290f426b47b767c7ce8c08e5f'
    }
    $exeHash = (Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash
    $asar = Get-PlainItem (Join-Path $exe.DirectoryName 'resources\app.asar') $false
    if (!$releasePairs.ContainsKey($exeHash) -or (Get-FileHash -LiteralPath $asar.FullName -Algorithm SHA256).Hash -ine $releasePairs[$exeHash]) {
        throw '此桌面版本尚未登记，或程序文件与官方版本不一致。请从原版入口启动，或安装支持此版本的工作台更新。'
    }
    return $exe.FullName
}

function Get-NativeBinary([string]$Repo) {
    $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
    $cpu = switch ($arch) {
        'AMD64' { 'x86_64' }
        'ARM64' { 'aarch64' }
        default { throw "当前发行支持 Windows x64 与 ARM64，无法识别架构：$arch" }
    }
    $target = "$cpu-pc-windows-msvc"
    foreach ($abi in @('msvc','gnullvm','gnu')) {
        $binary = Join-Path $Repo "bin\$cpu-pc-windows-$abi\talos-agw.exe"
        if (Test-Path -LiteralPath $binary) { return (Get-PlainItem $binary $false).FullName }
    }

    $manifest = Join-Path $Repo 'native\Cargo.toml'
    if (!(Test-Path -LiteralPath $manifest) -or !(Test-Path -LiteralPath (Join-Path $Repo 'native\Cargo.lock'))) {
        throw "缺少 $target 预编译运行时，请解压对应架构的完整发行包。"
    }
    $cargo = Get-Command cargo.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (!$cargo) { throw '从源码安装需要 Rust 与 MSVC 构建工具；也可解压预编译发行包安装。' }
    $buildDir = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) } else { Join-Path $Repo 'native\target' }
    $binary = Join-Path $buildDir "$target\release\talos-agw.exe"
    if ($DryRun) { return $binary }
    & $cargo.Source build --manifest-path $manifest --locked --release --target $target --target-dir $buildDir | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Rust 运行时构建失败，退出码 $LASTEXITCODE。" }
    return (Get-PlainItem $binary $false).FullName
}

function Import-ShortcutType {
    if ('Talos.Workbench.WindowsShortcut' -as [type]) { return }
    $dir = if ($PSScriptRoot -ieq $runtime) { $runtime } else { Join-Path (Split-Path -Parent $PSScriptRoot) 'src' }
    $source = Get-PlainItem (Join-Path $dir 'windows-shortcut.cs') $false
    Add-Type -TypeDefinition ([IO.File]::ReadAllText($source.FullName))
}

function Assert-Shortcut {
    if (!(Test-Path -LiteralPath $linkPath)) { return }
    $null = Get-PlainItem $linkPath $false
    Import-ShortcutType
    $link = [Talos.Workbench.WindowsShortcut]::Read($linkPath)
    if ($link.TargetPath -ine $powerShellExe -or $link.Arguments -cne $launchArgs -or $link.Description -cne $product) {
        throw "开始菜单中已有其他同名快捷方式：$linkPath"
    }
}

function Read-Runtime {
    Assert-PrivateDirectory $runtime
    $cfg = Read-Managed (Join-Path $runtime $marker)
    foreach ($entry in Get-ChildItem -LiteralPath $runtime -Force) {
        if ($entry.PSIsContainer -or ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            ($entry.Name -ne $marker -and $entry.Name -notin $cfg.files)) {
            throw "运行时包含未托管项目，已保留：$($entry.FullName)"
        }
    }
    return $cfg
}

function Install-Workbench {
    $app = Get-OfficialApp $AppPath
    $repo = Split-Path -Parent $PSScriptRoot
    $src = Join-Path $repo 'src'
    $sourceFiles = foreach ($name in @('windows-shortcut.cs','LICENSE','BRAND-ICONS-LICENSE')) {
        Get-PlainItem (Join-Path $src $name) $false
    }
    $notices = Join-Path $repo 'THIRD-PARTY-NOTICES.txt'
    if (Test-Path -LiteralPath $notices) { $sourceFiles += Get-PlainItem $notices $false }
    Assert-Shortcut
    if (Test-Path -LiteralPath $runtime) { $null = Read-Runtime }
    $binary = Get-NativeBinary $repo
    if ($DryRun) { Write-Output "将使用 $app 和 Rust 运行时 $binary，安装到 $root 并创建 $linkPath"; return }

    if (!(Test-Path -LiteralPath $root)) { New-PrivateRoot }
    $null = [IO.Directory]::CreateDirectory($programs)
    foreach ($name in @('cache','preferences','user')) {
        $dir = Join-Path $root $name
        if (!(Test-Path -LiteralPath $dir)) { $null = New-Item -ItemType Directory -Path $dir }
        Assert-PrivateDirectory $dir
    }
    $uuid = [guid]::NewGuid().ToString('N')
    $stage = Join-Path $root ("stage-" + $uuid)
    $backup = Join-Path $root ("previous-" + $uuid)
    $newLink = Join-Path $programs (".talos-agw-" + $uuid + ".lnk")
    $previousLink = Join-Path $programs (".talos-agw-old-" + $uuid + ".lnk")
    $swapped = $false
    $null = New-Item -ItemType Directory -Path $stage
    try {
        foreach ($entry in $sourceFiles) { [IO.File]::Copy($entry.FullName,(Join-Path $stage $entry.Name)) }
        [IO.File]::Copy($binary,(Join-Path $stage 'talos-agw.exe'))
        [IO.File]::Copy($PSCommandPath,(Join-Path $stage 'windows.ps1'))
        $cfg = @{ product=$product; schema=1; app=$app; files=@($sourceFiles.Name) + @('windows.ps1','talos-agw.exe') }
        [IO.File]::WriteAllText((Join-Path $stage $marker),($cfg | ConvertTo-Json))
        Import-ShortcutType
        [Talos.Workbench.WindowsShortcut]::Save($newLink,$powerShellExe,$launchArgs,$root,$app,$product)
        if (Test-Path -LiteralPath $runtime) { [IO.Directory]::Move($runtime,$backup) }
        [IO.Directory]::Move($stage,$runtime)
        $swapped = $true
        if (Test-Path -LiteralPath $linkPath) {
            [IO.File]::Replace($newLink,$linkPath,$previousLink)
        } else {
            [IO.File]::Move($newLink,$linkPath)
        }
    } catch {
        if ($swapped) { [IO.Directory]::Move($runtime,$stage) }
        if (Test-Path -LiteralPath $backup) { [IO.Directory]::Move($backup,$runtime) }
        throw
    } finally {
        if (Test-Path -LiteralPath $newLink) { [IO.File]::Delete($newLink) }
        if (Test-Path -LiteralPath $stage) { [IO.Directory]::Delete($stage,$true) }
    }
    if (Test-Path -LiteralPath $previousLink) { [IO.File]::Delete($previousLink) }
    if (Test-Path -LiteralPath $backup) { [IO.Directory]::Delete($backup,$true) }
    Write-Output "已安装。请正常退出 Antigravity，然后从开始菜单打开 TALOS Antigravity Workbench。"
}

function Launch-Workbench {
    $cfg = Read-Runtime
    $app = Get-OfficialApp $cfg.app
    $binary = Get-PlainItem (Join-Path $runtime 'talos-agw.exe') $false
    if (Get-Process -Name Antigravity -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app }) {
        throw 'Antigravity 已在运行。请保存工作、正常退出应用，再从工作台启动。'
    }
    if ($DryRun) { Write-Output "已验证应用与运行时：$app"; return }
    $env:LOCALAPPDATA = $local
    $env:APPDATA = [Environment]::GetFolderPath('ApplicationData')
    & $binary.FullName run --app $app --runtime $runtime
    if ($LASTEXITCODE -ne 0) { throw "工作台运行时退出（$LASTEXITCODE）。请从 PowerShell 运行 Launch 查看错误详情。" }
}

function Uninstall-Workbench {
    Assert-Shortcut
    if (Test-Path -LiteralPath $runtime) { $null = Read-Runtime }
    if ($DryRun) { Write-Output "将移除托管运行时和开始菜单入口，保留 $root 下的用户数据。"; return }
    if (Test-Path -LiteralPath $linkPath) { [IO.File]::Delete($linkPath) }
    if (Test-Path -LiteralPath $runtime) { [IO.Directory]::Delete($runtime,$true) }
    Write-Output '已卸载工作台。用户设置、自定义文件与缓存均已保留。'
}

if ($Action -eq 'VerifyApp') {
    if (!$AppPath) { throw 'VerifyApp 需要 -AppPath 指向已安装的 Antigravity.exe。' }
    $null = Get-OfficialApp $AppPath
    return
}

$lock = [Threading.Mutex]::new($false,("Global\" + $product + "-" + $sid.Value))
$acquired = $false
try {
    try { $acquired = $lock.WaitOne(0) } catch [Threading.AbandonedMutexException] { $acquired = $true }
    if (!$acquired) { throw '工作台正在运行或安装。请退出工作台后重试。' }
    if (Test-Path -LiteralPath $root) {
        Assert-PrivateDirectory $root
        $null = Read-Managed $managedRoot
        foreach ($name in @('cache','preferences','user')) {
            $dir = Join-Path $root $name
            if (Test-Path -LiteralPath $dir) { Assert-PrivateDirectory $dir }
        }
    } elseif ($Action -eq 'Launch') { throw '工作台尚未安装，请先运行 Install。' }
    switch ($Action) {
        'Install'   { Install-Workbench }
        'Launch'    { Launch-Workbench }
        'Uninstall' { Uninstall-Workbench }
    }
} catch {
    if ($FromShortcut) {
        Add-Type -AssemblyName System.Windows.Forms
        $null = [Windows.Forms.MessageBox]::Show($_.Exception.Message, 'TALOS Antigravity Workbench')
    }
    throw
} finally {
    if ($acquired) { $lock.ReleaseMutex() }
    $lock.Dispose()
}
