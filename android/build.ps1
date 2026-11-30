# Compile l'application Android PhoneLink sans Gradle : aapt2 -> javac -> d8 -> zipalign -> apksigner.
# Resultat : ..\PhoneLink-compagnon.apk (servi au telephone par PhoneLink sur le PC).
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:USERPROFILE 'Android\Sdk' }
$bt = Join-Path $sdk 'build-tools\36.0.0'
$jar = Join-Path $sdk 'platforms\android-36\android.jar'
$build = Join-Path $here 'build'
$out = Join-Path (Split-Path $here -Parent) 'PhoneLink-compagnon.apk'

if (-not (Test-Path $jar)) { throw "SDK Android introuvable : $jar" }
if (Test-Path $build) { Remove-Item -Recurse -Force $build }
New-Item -ItemType Directory -Force "$build\gen", "$build\classes", "$build\dex" | Out-Null

function Invoke-Tool([string]$exe, [string[]]$arguments) {
    & $exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "Echec : $exe" }
}

# Numero de version incremente a chaque compilation : le PC detecte ainsi les telephones a mettre a jour.
$verFile = Join-Path $here 'version.txt'
$code = 3
if (Test-Path $verFile) { $code = [int](Get-Content $verFile -Raw).Trim() + 1 }
Set-Content $verFile $code -Encoding ascii
$name = "1.$code"
Write-Host "Version $name (code $code)"

Write-Host "1/6 Ressources"
Invoke-Tool "$bt\aapt2.exe" @('compile', '--dir', "$here\res", '-o', "$build\res.zip")
Invoke-Tool "$bt\aapt2.exe" @('link', '-o', "$build\base.apk", '-I', $jar, '--manifest', "$here\AndroidManifest.xml",
    '--java', "$build\gen", '--min-sdk-version', '29', '--target-sdk-version', '34',
    '--version-code', "$code", '--version-name', $name, "$build\res.zip")

Write-Host "2/6 Java"
$sources = @(Get-ChildItem "$here\src", "$build\gen" -Recurse -Filter *.java | ForEach-Object { $_.FullName })
Invoke-Tool 'javac' (@('--release', '17', '-encoding', 'UTF-8', '-nowarn', '-classpath', $jar, '-d', "$build\classes") + $sources)

Write-Host "3/6 Dex"
$classes = @(Get-ChildItem "$build\classes" -Recurse -Filter *.class | ForEach-Object { $_.FullName })
Invoke-Tool "$bt\d8.bat" (@('--release', '--min-api', '29', '--lib', $jar, '--output', "$build\dex") + $classes)

Write-Host "4/6 Assemblage"
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
Copy-Item "$build\base.apk" "$build\unsigned.apk"
$zip = [System.IO.Compression.ZipFile]::Open("$build\unsigned.apk", 'Update')
[System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, "$build\dex\classes.dex", 'classes.dex') | Out-Null
$zip.Dispose()
Invoke-Tool "$bt\zipalign.exe" @('-p', '-f', '4', "$build\unsigned.apk", "$build\aligned.apk")

Write-Host "5/6 Cle de signature"
$ks = Join-Path $here 'phonelink.keystore'
if (-not (Test-Path $ks)) {
    Invoke-Tool 'keytool' @('-genkeypair', '-keystore', $ks, '-alias', 'phonelink', '-keyalg', 'RSA', '-keysize', '2048',
        '-validity', '10000', '-storepass', 'phonelink', '-keypass', 'phonelink', '-dname', 'CN=PhoneLink')
}

Write-Host "6/6 Signature"
Invoke-Tool "$bt\apksigner.bat" @('sign', '--ks', $ks, '--ks-pass', 'pass:phonelink', '--key-pass', 'pass:phonelink',
    '--out', $out, "$build\aligned.apk")
Set-Content ([IO.Path]::ChangeExtension($out, 'version')) $code -Encoding ascii
Write-Host "OK -> $out"
