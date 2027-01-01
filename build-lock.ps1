$ErrorActionPreference = 'Stop'
if (!$args.Count) { throw 'Usage: .\build-lock.ps1 cargo test --workspace --locked' }
$command = $args[0]
$arguments = @($args | Select-Object -Skip 1)
Push-Location -LiteralPath $PSScriptRoot
try {
    $common = git rev-parse --path-format=absolute --git-common-dir
    if ($LASTEXITCODE -ne 0) { throw 'Cannot locate shared Git directory' }
    $path = Join-Path $common 'horizon-build.lock'
    try {
        $lock = [IO.File]::Open($path, 'OpenOrCreate', 'ReadWrite', 'Read')
    } catch [IO.IOException] {
        if (($_.Exception.HResult -band 65535) -ne 32) { throw }
        $reader = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite')
        try { $owner = [IO.StreamReader]::new($reader).ReadToEnd() }
        finally { $reader.Dispose() }
        Write-Warning "Build busy. Retry later. $owner"
        exit 75
    }
    try {
        $info = "PID=$PID UTC=$([DateTime]::UtcNow.ToString('s')) worktree=$PSScriptRoot command=$command $($arguments[0])"
        $bytes = [Text.Encoding]::UTF8.GetBytes($info)
        $lock.SetLength(0)
        $lock.Write($bytes, 0, $bytes.Length)
        $lock.Flush()
        & $command @arguments
        $result = $LASTEXITCODE
    } finally { $lock.Dispose() }
} finally { Pop-Location }
exit $result
