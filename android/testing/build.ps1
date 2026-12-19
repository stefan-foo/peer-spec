#Requires -Version 7
[CmdletBinding()]
param(
    [string] $Sdk = (Join-Path $env:LOCALAPPDATA 'Android/Sdk'),
    [string] $Jdk = (Join-Path $env:ProgramFiles 'Android/Android Studio/jbr')
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$output = Join-Path (Split-Path (Split-Path $PSScriptRoot)) '.build/android'
$keystore = Join-Path $output 'debug.keystore'
if (!(Test-Path -LiteralPath $keystore)) { throw 'Build the production debug APK first.' }
$tools = Join-Path $Sdk 'build-tools/36.0.0'
$platform = Join-Path $Sdk 'platforms/android-36/android.jar'
$stage = Join-Path $output ([guid]::NewGuid().ToString('N'))
$classes = Join-Path $stage 'classes'
$dex = Join-Path $stage 'dex'
$null = New-Item -ItemType Directory -Path $classes, $dex -Force
try {
    $unsigned = Join-Path $stage 'fixture.apk'
    & "$tools/aapt2.exe" link -I $platform --min-sdk-version 34 --target-sdk-version 36 --manifest "$PSScriptRoot/AndroidManifest.xml" -o $unsigned
    $fixture = Join-Path $PSScriptRoot 'src/app/peerspec/phone/fixture'
    & "$Jdk/bin/javac.exe" --release 17 -encoding UTF-8 -classpath $platform -d $classes "$fixture/NearbyRunner.java" "$fixture/ReaderPreviewFixture.java" "$fixture/ModelPickerFixture.java" "$fixture/ConnectionsFixture.java"
    $jar = Join-Path $stage 'classes.jar'
    & "$Jdk/bin/jar.exe" cf $jar -C $classes .
    & "$Jdk/bin/java.exe" -cp "$tools/lib/d8.jar" com.android.tools.r8.D8 --min-api 34 --lib $platform --output $dex $jar
    & "$Jdk/bin/jar.exe" uf $unsigned -C $dex classes.dex
    $aligned = Join-Path $stage 'aligned.apk'
    & "$tools/zipalign.exe" -f 4 $unsigned $aligned
    $signed = Join-Path $output 'peer-spec-discovery-fixture.apk'
    & "$Jdk/bin/java.exe" -jar "$tools/lib/apksigner.jar" sign --ks $keystore --ks-pass pass:android --key-pass pass:android --out $signed $aligned
    & "$Jdk/bin/java.exe" -jar "$tools/lib/apksigner.jar" verify $signed
    Write-Output $signed
} finally {
    $resolved = (Resolve-Path -LiteralPath $stage).Path
    if ((Split-Path $resolved) -eq (Resolve-Path -LiteralPath $output).Path) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
