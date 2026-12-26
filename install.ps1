# Instalador de synapsis para Windows. En PowerShell:
# synapsis installer for Windows. In PowerShell:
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

    # The language: SYN_LANG, else the one synapsis already has, else (on a first
    # install, when someone can answer) a question that suggests Windows' language.
    $state = Join-Path $HOME '.local\share\synapsis\state.json'
    $saved = $null
    if (Test-Path $state) {
        $saved = (Get-Content $state -Raw | ConvertFrom-Json).language
        if ($saved -notin 'es', 'en') { $saved = $null }
    }
    $lang = if ($env:SYN_LANG -in 'es', 'en') { $env:SYN_LANG } elseif ($saved) { $saved }
            elseif ((Get-UICulture).TwoLetterISOLanguageName -eq 'es') { 'es' } else { 'en' }
    if (-not $env:SYN_LANG -and -not $saved -and -not (Test-Path $exe) -and -not [Console]::IsInputRedirected) {
        $suggested = if ($lang -eq 'es') { '1' } else { '2' }
        $answer = Read-Host "`n  Idioma / Language:  1) Español  2) English  [$suggested]"
        if (-not $answer) { $answer = $suggested }
        if ($answer -match '^(1|es)') { $lang = 'es' } elseif ($answer -match '^(2|en)') { $lang = 'en' }
    }
    function T($es, $en) { if ($lang -eq 'en') { $en } else { $es } }

    Write-Host (T '==> Descargando synapsis' '==> Downloading synapsis') -ForegroundColor Blue
    # Windows on ARM runs the x64 program too.
    if ($env:PROCESSOR_ARCHITECTURE -notin 'AMD64', 'ARM64') {
        throw (T "no hay synapsis para este Windows ($env:PROCESSOR_ARCHITECTURE); hace falta uno de 64 bits" `
                 "there is no synapsis for this Windows ($env:PROCESSOR_ARCHITECTURE); a 64-bit one is needed")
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
        if ($LASTEXITCODE) { throw (T 'el programa descargado no funciona' "the downloaded program doesn't work") }
        # An open program can't be replaced, but it can be renamed.
        Remove-Item $old -Force -ErrorAction Ignore
        if (Test-Path $exe) { Move-Item $exe $old -Force }
        Move-Item (Join-Path $tmp 'syn.exe') $exe
        Remove-Item $old -Force -ErrorAction Ignore # if syn is still open, it goes next time
        Write-Host "  ✓ $(T 'instalado' 'installed'): $exe ($version)" -ForegroundColor Green
    } finally {
        Remove-Item $tmp -Recurse -Force -ErrorAction Ignore
    }
    # The language chosen here, for synapsis too (an update keeps the one it had).
    if (-not $saved -or $env:SYN_LANG) { & $exe --language $lang | Out-Null }

    # In the user's PATH (no administrator needed), and in this window's too.
    $path = [Environment]::GetEnvironmentVariable('Path', 'User')
    $parts = @(if ($path) { $path -split ';' | Where-Object { $_ } })
    if ($parts -notcontains $bin) {
        [Environment]::SetEnvironmentVariable('Path', (@($parts) + $bin) -join ';', 'User')
        Write-Host "  ✓ $(T 'añadido a tu PATH' 'added to your PATH'): $bin" -ForegroundColor Green
    }
    if (($env:Path -split ';') -notcontains $bin) { $env:Path = "$bin;$env:Path" }

    Write-Host (T '==> Opcional' '==> Optional') -ForegroundColor Blue
    if (Get-Command ollama -ErrorAction Ignore) {
        Write-Host "  ✓ $(T 'Ollama (modelos locales)' 'Ollama (local models)')" -ForegroundColor Green
    } else {
        Write-Host "  ! $(T 'para modelos locales instala Ollama' 'for local models install Ollama'): https://ollama.com/download" -ForegroundColor Yellow
    }
    Write-Host "  · $(T 'se ve mejor en Windows Terminal (viene con Windows 11)' 'it looks best in Windows Terminal (it comes with Windows 11)')" -ForegroundColor DarkGray
    Write-Host ''
    Write-Host (T 'Listo. Escribe  syn  para empezar (syn --help para ver las opciones).' 'Done. Type  syn  to start (syn --help shows the options).') -ForegroundColor Green
}
