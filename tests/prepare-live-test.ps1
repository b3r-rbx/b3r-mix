# Gets a build machine ready to test the finished app with real sound. Only for a
# machine that is thrown away afterwards.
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

# Steam brings the driver for b3r Mix's own cables, a few minutes after it first starts.
$driver = "${env:CommonProgramFiles(x86)}\Steam\drivers\Windows10\x64\SteamStreamingMicrophone.inf"
for ($i = 0; $i -lt 200 -and -not (Test-Path $driver); $i++) { Start-Sleep 2 }
Write-Output "Steam's audio driver is there: $(Test-Path $driver), after $($i * 2) seconds"
Stop-Process -Name steam, steamwebhelper -Force -ErrorAction SilentlyContinue

# Desktop apps may use the microphone, which is off on a server.
$consent = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone'
foreach ($key in $consent, "$consent\NonPackaged", $consent.Replace('HKLM:', 'HKCU:'), "$($consent.Replace('HKLM:', 'HKCU:'))\NonPackaged") {
    New-Item $key -Force -ErrorAction SilentlyContinue | Out-Null
    Set-ItemProperty $key Value Allow -ErrorAction SilentlyContinue
}

# Lets the test click in the app's window. WebView2 ignores the environment variable
# for this when it runs as an administrator, as it does here.
$key = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'
New-Item $key -Force | Out-Null
Set-ItemProperty $key 'b3r-mix.exe' '--remote-debugging-port=9333'
