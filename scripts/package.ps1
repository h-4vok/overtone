$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Set-Location (Split-Path $PSScriptRoot)
bun run build
cargo build --manifest-path src-tauri/Cargo.toml --locked --release --bins --features tauri/custom-protocol
bunx tauri bundle --bundles nsis --config src-tauri/bundle.json
$target = 'src-tauri/target/release'
$out = 'artifacts/release'
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item "$target/bundle/nsis/*-setup.exe" $out
Compress-Archive -Force -Path "$target/overtone.exe","$target/overtone-desktop.exe",'LICENSE','README.md','THIRD_PARTY.md' -DestinationPath "$out/Overtone-portable-x64.zip"
Get-ChildItem $out -File | Where-Object Extension -in @('.zip','.exe') | ForEach-Object {
  (Get-FileHash $_.FullName).Hash.ToLowerInvariant() + '  ' + $_.Name
} | Set-Content "$out/SHA256SUMS.txt" -Encoding ascii
