# Compila e executa o Firefox RS no Windows.
# Configura o ambiente MSVC e garante que dbghelp.lib existe.
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

$msvcRoot = "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC"
$sdkRoot = "C:\Program Files (x86)\Windows Kits\10"
$msvc = Get-ChildItem $msvcRoot -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending | Select-Object -First 1
$sdk = Get-ChildItem "$sdkRoot\Lib" -Directory -ErrorAction SilentlyContinue |
       Where-Object { $_.Name -match '^10\.0\.' } |
       Sort-Object Name -Descending | Select-Object -First 1

if ($msvc -and $sdk) {
  $bin = "$($msvc.FullName)\bin\Hostx64\x64"
  $env:PATH = "$bin;$env:PATH"
  $env:INCLUDE = "$($msvc.FullName)\include;$sdkRoot\Include\$($sdk.Name)\ucrt;$sdkRoot\Include\$($sdk.Name)\um;$sdkRoot\Include\$($sdk.Name)\shared"
  $env:LIB = "$($msvc.FullName)\lib\x64;$sdkRoot\Lib\$($sdk.Name)\ucrt\x64;$sdkRoot\Lib\$($sdk.Name)\um\x64"

  # dbghelp.lib é opcional no SDK mas é exigido pelo linker do Rust.
  # Se não existir, geramos um a partir do dbghelp.dll do Windows.
  $official = "$sdkRoot\Debuggers\lib\x64\dbghelp.lib"
  if (-not (Test-Path $official)) {
    $local = Join-Path $PSScriptRoot "tools\dbghelp"
    New-Item -ItemType Directory -Force -Path $local | Out-Null
    $lib = Join-Path $local "dbghelp.lib"
    if (-not (Test-Path $lib)) {
      $dll = "$env:WINDIR\System32\dbghelp.dll"
      $def = Join-Path $local "dbghelp.def"
      $names = & "$bin\dumpbin.exe" /EXPORTS $dll |
               Where-Object { $_ -match '^\s+\d+\s+[0-9A-F]+\s+(\S+)' } |
               ForEach-Object { $matches[1] } | Sort-Object -Unique
      @("LIBRARY dbghelp", "EXPORTS") + $names | Set-Content $def
      & "$bin\lib.exe" "/DEF:$def" "/OUT:$lib" /MACHINE:X64 | Out-Null
    }
    $env:LIB = "$local;$env:LIB"
  } else {
    $env:LIB = "$sdkRoot\Debuggers\lib\x64;$env:LIB"
  }
}

Set-Location $PSScriptRoot
cargo run
