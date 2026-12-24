# Instalador de synapsis para Windows. En PowerShell:
#
#   irm https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.ps1 | iex
#
# Descarga el programa ya compilado y lo deja en ~\.local\bin\syn.exe, sin pedir
# permisos de administrador. Para quitarlo, borra ese archivo; tus chats y ajustes
# están en ~\.local\share\synapsis y ~\.config\synapsis.

# Everything inside a block, and errors with `throw`, never `exit`: with `| iex`
# an `exit` would close the user's window.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # the progress bar makes downloads very slow
    $releases = if ($env:SYNAPSIS_RELEASES) { $env:SYNAPSIS_RELEASES } else { 'https://github.com/Aleksis2099/synapsis/releases/latest/download' }
    $prefix = if ($env:SYNAPSIS_PREFIX) { $env:SYNAPSIS_PREFIX } else { Join-Path $HOME '.local' }
    $bin = Join-Path $prefix 'bin'
    $exe = Join-Path $bin 'syn.exe'
    $old = Join-Path $bin 'syn.old.exe'
    $name = 'syn-x86_64-pc-windows-msvc.zip'

    Write-Host '==> Descargando synapsis' -ForegroundColor Blue
    # Windows on ARM runs the x64 program too.
    if ($env:PROCESSOR_ARCHITECTURE -notin 'AMD64', 'ARM64') {
        throw "no hay synapsis para este Windows ($env:PROCESSOR_ARCHITECTURE); hace falta uno de 64 bits"
    }
    $tmp = Join-Path $bin ".syn-$([guid]::NewGuid().ToString('N'))"
    New-Item -ItemType Directory -Force $tmp | Out-Null
    try {
        $zip = Join-Path $tmp $name
        if ($releases -like 'file://*') {
            Copy-Item (Join-Path ($releases -replace '^file://', '') $name) $zip
        } else {
            Invoke-WebRequest -UseBasicParsing "$releases/$name" -OutFile $zip
        }
        Expand-Archive $zip $tmp -Force
        # Nothing is replaced unless the new program runs.
        $version = & (Join-Path $tmp 'syn.exe') --version
        if ($LASTEXITCODE) { throw 'el programa descargado no funciona' }
        # An open program can't be replaced, but it can be renamed.
        Remove-Item $old -Force -ErrorAction Ignore
        if (Test-Path $exe) { Move-Item $exe $old -Force }
        Move-Item (Join-Path $tmp 'syn.exe') $exe
        Remove-Item $old -Force -ErrorAction Ignore # if syn is still open, it goes next time
        Write-Host "  ✓ instalado: $exe ($version)" -ForegroundColor Green
    } finally {
        Remove-Item $tmp -Recurse -Force -ErrorAction Ignore
    }

    # In the user's PATH (no administrator needed), and in this window's too.
    $path = [Environment]::GetEnvironmentVariable('Path', 'User')
    $parts = @(if ($path) { $path -split ';' | Where-Object { $_ } })
    if ($parts -notcontains $bin) {
        [Environment]::SetEnvironmentVariable('Path', (@($parts) + $bin) -join ';', 'User')
        Write-Host "  ✓ añadido a tu PATH: $bin" -ForegroundColor Green
    }
    if (($env:Path -split ';') -notcontains $bin) { $env:Path = "$bin;$env:Path" }

    Write-Host '==> Opcional' -ForegroundColor Blue
    if (Get-Command ollama -ErrorAction Ignore) {
        Write-Host '  ✓ Ollama (modelos locales)' -ForegroundColor Green
    } else {
        Write-Host '  ! para modelos locales instala Ollama: https://ollama.com/download' -ForegroundColor Yellow
    }
    Write-Host '  · se ve mejor en Windows Terminal (viene con Windows 11)' -ForegroundColor DarkGray
    Write-Host ''
    Write-Host 'Listo. Escribe  syn  para empezar (syn --help para ver las opciones).' -ForegroundColor Green
}
