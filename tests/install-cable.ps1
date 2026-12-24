# Gives a build machine without a sound card a virtual cable to play on.
$ErrorActionPreference = 'Stop'
$folder = Join-Path $env:RUNNER_TEMP 'vb-cable'
$zip = "$folder.zip"

Invoke-WebRequest 'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip' -OutFile $zip
Expand-Archive $zip $folder -Force

# Windows would otherwise ask on the screen whether to trust the driver's maker.
$store = Get-Item 'Cert:\LocalMachine\TrustedPublisher'
$store.Open('ReadWrite')
Get-ChildItem $folder -Filter *.cat | ForEach-Object {
    $signature = Get-AuthenticodeSignature $_.FullName
    Write-Output "$($_.Name): $($signature.Status) $($signature.SignerCertificate.Subject)"
    if ($signature.Status -eq 'Valid') { $store.Add($signature.SignerCertificate) }
}
$store.Close()

$setup = Start-Process (Join-Path $folder 'VBCABLE_Setup_x64.exe') '-i', '-h' -WorkingDirectory $folder -PassThru
if ($setup.WaitForExit(90000)) { Write-Output "The setup ended with code $($setup.ExitCode)." }
else { $setup.Kill(); Write-Output 'The setup did not finish in time.' }

Start-Service AudioEndpointBuilder, Audiosrv
for ($i = 0; $i -lt 20; $i++) {
    $found = Get-PnpDevice -Class AudioEndpoint -Status OK -ErrorAction SilentlyContinue
    if ($found) { break }
    Start-Sleep 1
}
if (-not $found) { throw 'No sound device appeared.' }
$found | ForEach-Object { Write-Output $_.FriendlyName }
