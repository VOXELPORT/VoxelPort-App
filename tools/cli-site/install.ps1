# Installs the VoxelPort terminal app on Windows:  irm https://cli.voxelport.in/install.ps1 | iex
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $base = if ($env:VOXELPORT_BASE) { $env:VOXELPORT_BASE } else { 'https://cli.voxelport.in' }
    $file = 'voxelport-tui.exe'
    if (-not [Environment]::Is64BitOperatingSystem) { throw 'A 64-bit Windows is needed.' }

    $dir = Join-Path $env:LOCALAPPDATA 'Programs\voxelport-tui'
    New-Item -ItemType Directory -Force $dir | Out-Null
    $new = Join-Path $dir "$file.new"

    Write-Host "Downloading $file..."
    Invoke-WebRequest -UseBasicParsing "$base/$file" -OutFile $new
    $sums = (Invoke-WebRequest -UseBasicParsing "$base/SHA256SUMS").Content
    if ($sums -is [byte[]]) { $sums = [Text.Encoding]::ASCII.GetString($sums) }
    $line = $sums -split "`n" | Where-Object { $_.Trim().EndsWith(" $file") } | Select-Object -First 1
    if (-not $line -or (Get-FileHash $new -Algorithm SHA256).Hash -ne ($line.Trim() -split '\s+')[0]) {
        Remove-Item -LiteralPath $new
        throw 'The download does not match its checksum; nothing was installed.'
    }
    try { Move-Item -LiteralPath $new -Destination (Join-Path $dir $file) -Force }
    catch { throw 'Close VoxelPort (stop the server, press q) and run this again.' }

    # The short name, unless something else is already called that.
    $short = 'vp'
    $other = Get-Command vp -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($other -and $other.Source -ne (Join-Path $dir 'vp.cmd')) {
        $short = 'voxelport-tui'
        Write-Host "Not adding 'vp': you already have one."
    } else {
        Set-Content -LiteralPath (Join-Path $dir 'vp.cmd') -Encoding Ascii -Value '@"%~dp0voxelport-tui.exe" %*'
    }

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($userPath -split ';') -notcontains $dir) {
        [Environment]::SetEnvironmentVariable('Path', ((@($userPath, $dir) | Where-Object { $_ }) -join ';'), 'User')
        $env:Path = "$env:Path;$dir"
    }
    Write-Host "Installed $(& (Join-Path $dir $file) --version)"
    Write-Host "Start it with:  $short"
}
