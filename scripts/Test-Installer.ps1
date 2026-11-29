[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Installer,
    [ValidateSet('x64','x86')][string]$Architecture = 'x64',
    [string]$PreviousInstaller,
    [string]$OtherArchitectureInstaller,
    [string]$Destination = 'artifacts/installer-tests'
)
$ErrorActionPreference = 'Stop'
$workspace = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
function InWorkspace([string]$path) {
    $full = if ([IO.Path]::IsPathRooted($path)) { [IO.Path]::GetFullPath($path) } else { [IO.Path]::GetFullPath((Join-Path $workspace $path)) }
    if (!$full.StartsWith($workspace + [IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)) { throw 'La prueba solo utiliza rutas dentro del proyecto.' }
    return $full
}
$installerPath = InWorkspace $Installer
$initialInstaller = if ($PreviousInstaller) { InWorkspace $PreviousInstaller } else { $installerPath }
$peerInstaller = if ($OtherArchitectureInstaller) { InWorkspace $OtherArchitectureInstaller } else { $null }
$otherArchitecture = if ($Architecture -eq 'x64') { 'x86' } else { 'x64' }
if ($peerInstaller -and ![Environment]::Is64BitOperatingSystem) {
    throw 'La prueba de coexistencia requiere Windows de 64 bits.'
}
$destinationPath = InWorkspace $Destination
$root = Join-Path $destinationPath ("$Architecture-" + [guid]::NewGuid().ToString('N'))
$install = Join-Path $root ('Installed Reader ' + [char]0x96EA)
$otherInstall = Join-Path $root 'Other architecture'
$key = "HKCU:\Software\CrabPDF\Installations\$Architecture"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\CrabPDF-$Architecture"
$fileTypes = [ordered]@{
    '.pdf'=210; '.epub'=211; '.djvu'=212; '.djv'=212
    '.cbz'=213; '.cbr'=213; '.cb7'=213; '.cbt'=213
}
$views = @([Microsoft.Win32.RegistryView]::Registry32)
if ([Environment]::Is64BitOperatingSystem) { $views += [Microsoft.Win32.RegistryView]::Registry64 }

function ReadValue([Microsoft.Win32.RegistryKey]$hive, [string]$subkey, [string]$name) {
    $node = $hive.OpenSubKey($subkey)
    if (!$node) { return $null }
    try { return $node.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) }
    finally { $node.Dispose() }
}
function RegistryKeyExists([Microsoft.Win32.RegistryKey]$hive, [string]$subkey) {
    $node = $hive.OpenSubKey($subkey)
    if (!$node) { return $false }
    $node.Dispose()
    return $true
}
function DefaultPdfState {
    $classes = [Microsoft.Win32.RegistryKey]::OpenBaseKey('ClassesRoot', 'Default')
    try {
        $user = [Microsoft.Win32.Registry]::CurrentUser
        $choice = 'Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.pdf\UserChoice'
        return ([ordered]@{
            prog_id=(ReadValue $user $choice 'ProgId')
            hash=(ReadValue $user $choice 'Hash')
            merged_default=(ReadValue $classes '.pdf' '')
        } | ConvertTo-Json -Compress)
    } finally { $classes.Dispose() }
}
function AssertDefaultUnchanged {
    if ((DefaultPdfState) -cne $defaultBefore) { throw 'La elección predeterminada para PDF cambió durante la prueba.' }
}
function AssertRegistration([string]$arch, [string]$directory, [bool]$registered) {
    $capabilities = "Software\CrabPDF\Installations\$arch\Capabilities"
    $name = "CrabPDF ($arch)"
    foreach ($view in $views) {
        $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser', $view)
        try {
            $entry = ReadValue $hive 'Software\RegisteredApplications' $name
            if ($registered) {
                if ($entry -cne $capabilities -or
                    (ReadValue $hive $capabilities 'ApplicationName') -cne $name -or
                    ![string](ReadValue $hive $capabilities 'ApplicationDescription')) {
                    throw "Capabilities incompletas para $arch en $view."
                }
            } elseif ($null -ne $entry -or (RegistryKeyExists $hive $capabilities)) {
                throw "Quedó un registro de aplicaciones predeterminadas para $arch en $view."
            }
            foreach ($extension in $fileTypes.Keys) {
                $id = "CrabPDF.$arch"
                if ($extension -ne '.pdf') { $id += $extension }
                $prog = "Software\Classes\$id"
                $openWith = ReadValue $hive "Software\Classes\$extension\OpenWithProgids" $id
                if ($registered) {
                    $command = '"' + (Join-Path $directory 'crabpdf.exe') + '" -- "%1"'
                    $friendly = '@' + (Join-Path $directory 'crabpdf.exe') + ',-' + $fileTypes[$extension]
                    $iconIndex = if ($extension -eq '.pdf') { -102 } else { 0 }
                    $icon = '"' + (Join-Path $directory 'crabpdf.exe') + '",' + $iconIndex
                    if ($null -eq $openWith -or [string]$openWith -cne '' -or
                        (ReadValue $hive "$capabilities\FileAssociations" $extension) -cne $id -or
                        (ReadValue $hive "$prog\shell\open\command" '') -cne $command -or
                        (ReadValue $hive $prog 'FriendlyTypeName') -cne $friendly -or
                        (ReadValue $hive "$prog\DefaultIcon" '') -cne $icon) {
                        throw "Asociación incompleta para $extension / $arch en $view."
                    }
                } elseif ($null -ne $openWith -or (RegistryKeyExists $hive $prog)) {
                    throw "Quedó una asociación $extension / $arch en $view."
                }
            }
        } finally { $hive.Dispose() }
    }
    AssertDefaultUnchanged
}
function AssertCleanInstallTarget([string]$arch) {
    foreach ($view in $views) {
        $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser', $view)
        try {
            if ((RegistryKeyExists $hive "Software\CrabPDF\Installations\$arch") -or
                (RegistryKeyExists $hive "Software\Microsoft\Windows\CurrentVersion\Uninstall\CrabPDF-$arch")) {
                throw "Ya existe una instalación $arch. La prueba no la modificará."
            }
        } finally { $hive.Dispose() }
    }
    $name = "CrabPDF ($arch)"
    $startMenu = [Environment]::GetFolderPath('Programs', 'DoNotVerify')
    $desktop = [Environment]::GetFolderPath('DesktopDirectory', 'DoNotVerify')
    if (!$startMenu -or !$desktop -or (Test-Path -LiteralPath (Join-Path $startMenu $name)) -or
        (Test-Path -LiteralPath (Join-Path $desktop "$name.lnk"))) {
        throw "Los accesos directos de $arch no se pueden aislar."
    }
    if ($defaultBefore -match [regex]::Escape("CrabPDF.$arch")) {
        throw "La prueba preservará la elección PDF existente de CrabPDF ($arch)."
    }
    AssertRegistration $arch '' $false
}
$defaultBefore = DefaultPdfState
AssertCleanInstallTarget $Architecture
if ($peerInstaller) { AssertCleanInstallTarget $otherArchitecture }
New-Item -ItemType Directory -Force -Path $root | Out-Null
function RunInstaller([string]$exe,[string]$arguments,[int]$expected=0) {
    $process = Start-Process -FilePath $exe -ArgumentList $arguments -PassThru -WindowStyle Hidden
    if (!$process.WaitForExit(60000)) { throw 'El instalador excedio 60 segundos. No se terminaran procesos ajenos.' }
    if ($process.ExitCode -ne $expected) { throw "$([IO.Path]::GetFileName($exe)) $arguments devolvió $($process.ExitCode); se esperaba $expected." }
}
function CheckPayload {
    $manifest = Get-Content -Raw -LiteralPath (Join-Path $install 'manifest.json') | ConvertFrom-Json
    foreach ($file in $manifest.files) {
        $path = Join-Path $install $file.path
        if ((Get-Item -LiteralPath $path).Length -ne $file.bytes -or (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $file.sha256) { throw "Archivo instalado incorrecto: $($file.path)" }
    }
    return @($manifest.files).Count
}
function AssertAssociationChoice([string]$directory, [bool]$on) {
    $choice = if ($on) { 'OpenWith=1' } else { 'OpenWith=0' }
    $marker = Join-Path $directory 'crabpdf-install.ini'
    if (!(Select-String -LiteralPath $marker -SimpleMatch -Pattern $choice -Quiet) -or
        !(Select-String -LiteralPath $marker -SimpleMatch -Pattern 'AssociationMaintenance=1' -Quiet)) {
        throw 'No se guardó la opción de asociaciones.'
    }
}
function RemoveInstall([string]$arch, [string]$directory) {
    $installKey = "HKCU:\Software\CrabPDF\Installations\$arch"
    $arpKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\CrabPDF-$arch"
    $uninstaller = Join-Path $directory 'uninstall.exe'
    RunInstaller $uninstaller '/S'
    $deadline = (Get-Date).AddSeconds(30)
    while (((Test-Path $installKey) -or (Test-Path -LiteralPath $uninstaller)) -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 100
    }
    if ((Test-Path $installKey) -or (Test-Path $arpKey) -or (Test-Path -LiteralPath $uninstaller) -or
        (Test-Path -LiteralPath (Join-Path $directory 'crabpdf.exe'))) {
        throw "Desinstalación incompleta para $arch."
    }
    AssertRegistration $arch '' $false
}
function EnsureTestInstallRemoved([string]$arch, [string]$directory) {
    $location = ReadValue ([Microsoft.Win32.Registry]::CurrentUser) "Software\CrabPDF\Installations\$arch" 'InstallLocation'
    if ($location -ceq $directory -and (Test-Path -LiteralPath (Join-Path $directory 'uninstall.exe'))) {
        RemoveInstall $arch $directory
    }
}

try {
    # An unrelated existing directory must be rejected, without altering its sentinel.
    $unrelated = Join-Path $root 'Unrelated folder'
    New-Item -ItemType Directory -Path $unrelated | Out-Null
    [IO.File]::WriteAllText((Join-Path $unrelated 'keep.txt'), 'preserve')
    RunInstaller $installerPath ("/S /NOINTEGRATION /D=$unrelated") 3
    if ((Get-Content -Raw -LiteralPath (Join-Path $unrelated 'keep.txt')) -ne 'preserve' -or (Test-Path $key)) { throw 'La ruta ajena se modifico.' }
    RunInstaller $installerPath "/S /UPDATE /D=$install" 3
    RunInstaller $initialInstaller ("/S /NOINTEGRATION /D=$install")
    CheckPayload | Out-Null
    if ((Get-ItemProperty -LiteralPath $key).InstallLocation -ne $install) { throw 'Registro de instalacion incorrecto.' }
    $signature = (Get-AuthenticodeSignature -LiteralPath (Join-Path $install 'uninstall.exe')).Status.ToString()
    [IO.File]::WriteAllText((Join-Path $install 'my-document.txt'), 'preserve')
    # Simulate the reader closing after launching the in-app installer.
    $runningExe = [IO.File]::Open((Join-Path $install 'crabpdf.exe'),[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try {
        $update = Start-Process -FilePath $installerPath -ArgumentList "/S /UPDATE /D=$install" -PassThru -WindowStyle Hidden
        if ($update.WaitForExit(1500)) { throw "La actualización no esperó al lector: $($update.ExitCode)" }
        RunInstaller $installerPath "/S /UPDATE /D=$install" 6
    } finally { $runningExe.Dispose() }
    if (!$update.WaitForExit(60000) -or $update.ExitCode -ne 0) { throw 'Falló la actualización desde CrabPDF.' }
    $count = CheckPayload
    $expectedVersion = (Get-Item -LiteralPath $installerPath).VersionInfo.FileVersion
    if ((Get-ItemProperty -LiteralPath $uninstallKey).DisplayVersion -ne $expectedVersion) { throw 'No se registró la versión instalada.' }
    if (Select-String -LiteralPath (Join-Path $install 'crabpdf-install.ini') -Pattern '^(Menu|Desktop|OpenWith)=1$' -Quiet) { throw 'La actualización activó integraciones que estaban deshabilitadas.' }
    AssertRegistration $Architecture $install $false
    AssertAssociationChoice $install $false
    if ((Get-Content -Raw -LiteralPath (Join-Path $install 'my-document.txt')) -ne 'preserve') { throw 'La actualizacion modifico archivos ajenos.' }
    # A read failure while staging user files must leave the active payload intact.
    $protected = [IO.File]::Open((Join-Path $install 'my-document.txt'), [IO.FileMode]::Open,
        [IO.FileAccess]::Read, [IO.FileShare]::None)
    try { RunInstaller $installerPath "/S /UPDATE /D=$install" 5 } finally { $protected.Dispose() }
    CheckPayload | Out-Null
    if (Test-Path -LiteralPath "$install.crabpdf-update") { throw 'La preparación fallida dejó un registro de actualización.' }

    # Emulate a crash between the two directory renames. Setup must recover the
    # original from its journal before it tries to validate the active installation.
    $journal = InWorkspace "$install.crabpdf-update"
    $backup = InWorkspace "$install.crabpdf-previous"
    [IO.File]::WriteAllText($journal, ($Architecture + [char]10 + $install))
    [IO.Directory]::Move($install, $backup)
    RunInstaller $installerPath "/S /UPDATE /D=$install"
    CheckPayload | Out-Null
    if ((Test-Path -LiteralPath $journal) -or (Test-Path -LiteralPath $backup)) {
        throw 'La recuperación dejó una transacción pendiente.'
    }
    if ((Get-Content -Raw -LiteralPath (Join-Path $install 'my-document.txt')) -ne 'preserve') {
        throw 'La recuperación modificó un archivo ajeno.'
    }
    # Keeping an open executable catches updates and uninstall while the app runs.
    $lockedExe = [IO.File]::Open((Join-Path $install 'crabpdf.exe'),[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try { RunInstaller $installerPath ("/S /NOINTEGRATION /D=$install") 4 } finally { $lockedExe.Dispose() }
    CheckPayload | Out-Null
    RemoveInstall $Architecture $install
    if ((Get-Content -Raw -LiteralPath (Join-Path $install 'my-document.txt')) -ne 'preserve') { throw 'La desinstalacion borro archivos ajenos.' }

    # A clean install into a fresh directory exercises the actual default.
    $install = Join-Path $root ('Registered Reader ' + [char]0x96EA)
    RunInstaller $installerPath "/S /D=$install"
    AssertRegistration $Architecture $install $true
    AssertAssociationChoice $install $true

    # User-facing maintenance reuses the installed registration while CrabPDF runs.
    $runningExe = [IO.File]::Open((Join-Path $install 'crabpdf.exe'),[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try {
        $uninstaller = Join-Path $install 'uninstall.exe'
        RunInstaller $uninstaller "/S /ASSOCIATIONS=invalid _?=$install" 7
        AssertRegistration $Architecture $install $true
        RunInstaller $uninstaller "/S /ASSOCIATIONS=off _?=$install"
        AssertRegistration $Architecture $install $false
        AssertAssociationChoice $install $false
        RunInstaller $uninstaller "/S /ASSOCIATIONS=on _?=$install"
        AssertRegistration $Architecture $install $true
        AssertAssociationChoice $install $true
    } finally { $runningExe.Dispose() }

    # Simulate a conflicting Open command on the fixture's own ProgID after the
    # file transaction. The installed reader and preference must survive.
    $commandKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Software\Classes\CrabPDF.$Architecture\shell\open\command", $true)
    $original = $commandKey.GetValue('')
    $conflict = '"' + (Join-Path $root 'Other executable.exe') + '" -- "%1"'
    try {
        $commandKey.SetValue('', $conflict)
        RunInstaller $installerPath "/S /UPDATE /D=$install" 7
        CheckPayload | Out-Null
        AssertAssociationChoice $install $true
        if ($commandKey.GetValue('') -ne $conflict -or
            !(Select-String -LiteralPath (Join-Path $install 'crabpdf-install.ini') -Pattern '^AssociationsPending=1$' -Quiet)) {
            throw 'La instalación parcial no quedó marcada o cambió el comando en conflicto.'
        }
    } finally {
        $commandKey.SetValue('', $original)
        $commandKey.Dispose()
    }
    RunInstaller (Join-Path $install 'uninstall.exe') "/S /ASSOCIATIONS=repair _?=$install"
    AssertRegistration $Architecture $install $true
    if (!(Select-String -LiteralPath (Join-Path $install 'crabpdf-install.ini') -Pattern '^AssociationsPending=0$' -Quiet)) {
        throw 'La reparación no confirmó el registro.'
    }

    # Repair regenerates a missing association. An explicit opt-out on upgrade
    # removes the complete registration and remains selected during later repair.
    $iconKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Software\Classes\CrabPDF.$Architecture\DefaultIcon", $true)
    try { $iconKey.DeleteValue('') } finally { $iconKey.Dispose() }
    RunInstaller $installerPath "/S /UPDATE /D=$install"
    AssertRegistration $Architecture $install $true
    RunInstaller $installerPath "/S /UPDATE /NOASSOCIATIONS /D=$install"
    AssertRegistration $Architecture $install $false
    AssertAssociationChoice $install $false
    RunInstaller $installerPath "/S /UPDATE /D=$install"
    AssertRegistration $Architecture $install $false
    AssertAssociationChoice $install $false
    RunInstaller (Join-Path $install 'uninstall.exe') "/S /ASSOCIATIONS=on _?=$install"
    AssertRegistration $Architecture $install $true

    $coexistence = $null
    if ($peerInstaller) {
        RunInstaller $peerInstaller "/S /D=$otherInstall"
        AssertRegistration $Architecture $install $true
        AssertRegistration $otherArchitecture $otherInstall $true
        RemoveInstall $otherArchitecture $otherInstall
        AssertRegistration $Architecture $install $true
        RunInstaller $peerInstaller "/S /D=$otherInstall"
        AssertRegistration $otherArchitecture $otherInstall $true
        RemoveInstall $Architecture $install
        AssertRegistration $otherArchitecture $otherInstall $true
        RemoveInstall $otherArchitecture $otherInstall
        $coexistence = $true
    } else {
        RemoveInstall $Architecture $install
    }

    $report = @{
        architecture=$Architecture; payload_files=$count
        installer_sha256=(Get-FileHash -LiteralPath $installerPath -Algorithm SHA256).Hash.ToLowerInvariant()
        uninstaller_authenticode=$signature
        installation=$true; manifest_verified=$true; upgrade=$true; waits_for_reader=$true; rejects_concurrent_setup=$true
        rejects_unrelated_directory=$true; rejects_locked_executable=$true
        survives_staging_failure=$true; recovers_interrupted_swap=$true
        uninstall=$true; preserves_unrelated_files=$true; registry_removed=$true
        gui_reviewed=$false
        previous_installer_version=(Get-Item -LiteralPath $initialInstaller).VersionInfo.FileVersion
        previous_installer_sha256=(Get-FileHash -LiteralPath $initialInstaller -Algorithm SHA256).Hash.ToLowerInvariant()
        associations_enabled_by_default=$true; associations_opt_out=$true
        association_repair=$true; association_maintenance=$true; association_cleanup=$true; partial_registration_recovery=$true
        open_with_registered=$true; default_apps_registered=$true; document_icon_registered=$true
        pdf_default_unchanged=$true; unicode_install_path=$true
        registry_views=@($views | ForEach-Object { $_.ToString() })
        arch_coexistence=$coexistence
    }
    $report | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $root 'validation.json') -Encoding UTF8
    Write-Output "Verificacion aprobada: $root"
} finally {
    EnsureTestInstallRemoved $Architecture $install
    if ($peerInstaller) { EnsureTestInstallRemoved $otherArchitecture $otherInstall }
}
