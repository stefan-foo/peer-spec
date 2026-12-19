#Requires -Version 7
<#
.SYNOPSIS
    Builds a local debug APK or an aligned APK for separate release signing.

.PARAMETER Unsigned
    Run the tests and build without reading or creating a signing key. Sign the result before installation.
#>
[CmdletBinding()]
param(
    [string] $Sdk = $env:ANDROID_HOME,
    [string] $Jdk,
    [switch] $Unsigned
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (-not $Sdk) { $Sdk = Join-Path $env:LOCALAPPDATA 'Android/Sdk' }
if (-not $Jdk) {
    $studioJdk = Join-Path $env:ProgramFiles 'Android/Android Studio/jbr'
    $Jdk = if (Test-Path -LiteralPath $studioJdk) { $studioJdk } else { $env:JAVA_HOME }
}
if (-not $Jdk) { throw 'Set -Jdk to a JDK 17 or newer installation.' }
$tools = Join-Path $Sdk 'build-tools/36.0.0'
$platform = Join-Path $Sdk 'platforms/android-36/android.jar'
$zxingSources = Join-Path $PSScriptRoot 'vendor/zxing-core-3.5.4-sources.jar'
$zxingSha256 = 'A611E3B63B661AEB2A81B8B4F4BDE2DAACE1E2976ADBB37917A674A0019C8FAC'
if (-not (Test-Path -LiteralPath $zxingSources)) { throw 'The reviewed ZXing source archive is missing.' }
if ((Get-FileHash -LiteralPath $zxingSources -Algorithm SHA256).Hash -ne $zxingSha256) {
    throw 'The reviewed ZXing source archive does not match its recorded SHA-256.'
}
$jsoup = Join-Path $PSScriptRoot 'vendor/jsoup-1.24.1.jar'
if ((Get-FileHash -LiteralPath $jsoup -Algorithm SHA256).Hash -ne 'FABBB4AAF7FB5340AED0613826ECD110427999D765D8E0367CEDDE2950D7097C') {
    throw 'The jsoup parser does not match its reviewed SHA-256.'
}
$output = Join-Path (Split-Path $PSScriptRoot) '.build/android'
$stage = Join-Path $output ([Guid]::NewGuid().ToString('N'))
$classes = Join-Path $stage 'classes'
$generated = Join-Path $stage 'generated'
$dex = Join-Path $stage 'dex'
$null = New-Item -ItemType Directory -Force -Path $classes, $generated, $dex

try {
    $testClasses = Join-Path $stage 'test-classes'
    $null = New-Item -ItemType Directory -Path $testClasses
    $sourceRoot = Join-Path $PSScriptRoot 'src/main/java'
    $testPackage = Join-Path $PSScriptRoot 'tests/app/peerspec/phone'
    $tests = @(Get-ChildItem -LiteralPath $testPackage -Filter '*Test.java' -File | Sort-Object Name)
    & "$Jdk/bin/javac.exe" --release 17 -proc:none -encoding UTF-8 -classpath $jsoup -sourcepath "$sourceRoot;$zxingSources" -d $testClasses $tests.FullName
    $fixturePackage = Join-Path $testClasses 'app/peerspec/phone'
    $null = New-Item -ItemType Directory -Path $fixturePackage -Force
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'tests/fixtures/nearby-qr.txt') -Destination $fixturePackage
    foreach ($test in $tests) {
        & "$Jdk/bin/java.exe" -cp "$testClasses;$jsoup" "app.peerspec.phone.$($test.BaseName)"
    }
    $compileResources = @()
    if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'res')) {
        $resources = Join-Path $stage 'resources.zip'
        & "$tools/aapt2.exe" compile --dir "$PSScriptRoot/res" -o $resources
        $compileResources = @($resources)
    }
    $unaligned = Join-Path $stage 'unsigned.apk'
    $assets = Join-Path $stage 'assets'
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'assets') -Destination $assets -Recurse
    Copy-Item -LiteralPath (Join-Path (Split-Path $PSScriptRoot) 'LICENSE') -Destination $assets
    & "$tools/aapt2.exe" link -I $platform --min-sdk-version 29 --target-sdk-version 36 --manifest "$PSScriptRoot/AndroidManifest.xml" --java $generated -A $assets -o $unaligned @compileResources

    $sources = @(Get-ChildItem -Path "$PSScriptRoot/src/main/java", $generated -Recurse -Filter '*.java' -File)
    $sourceList = Join-Path $stage 'sources.txt'
    $sources | ForEach-Object { '"' + $_.FullName.Replace('\', '/') + '"' } | Set-Content -Encoding utf8NoBOM -LiteralPath $sourceList
    & "$Jdk/bin/javac.exe" --release 17 -proc:none -encoding UTF-8 -classpath "$platform;$jsoup" -sourcepath "$sourceRoot;$zxingSources" -d $classes "@$sourceList"
    $archive = Join-Path $stage 'classes.jar'
    & "$Jdk/bin/jar.exe" cf $archive -C $classes .
    & "$Jdk/bin/java.exe" -cp "$tools/lib/d8.jar" com.android.tools.r8.D8 --min-api 29 --lib $platform --output $dex $archive $jsoup
    & "$Jdk/bin/jar.exe" uf $unaligned -C $dex classes.dex
    $aligned = Join-Path $stage 'aligned.apk'
    & "$tools/zipalign.exe" -p -f 4 $unaligned $aligned

    if ($Unsigned) {
        $apk = Join-Path $output 'peer-spec-unsigned.apk'
        Copy-Item -LiteralPath $aligned -Destination $apk -Force
        Write-Output $apk
        return
    }

    $keystore = Join-Path $output 'debug.keystore'
    if (-not (Test-Path -LiteralPath $keystore)) {
        & "$Jdk/bin/keytool.exe" -genkeypair -keystore $keystore -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -storepass android -keypass android -dname 'CN=Peer Spec local debug'
    }
    $signed = Join-Path $stage 'peer-spec-debug.apk'
    & "$Jdk/bin/java.exe" -jar "$tools/lib/apksigner.jar" sign --ks $keystore --ks-pass pass:android --key-pass pass:android --out $signed $aligned
    & "$Jdk/bin/java.exe" -jar "$tools/lib/apksigner.jar" verify --verbose $signed
    $apk = Join-Path $output 'peer-spec-debug.apk'
    Copy-Item -LiteralPath $signed -Destination $apk -Force
    Write-Output $apk
} finally {
    # The directory is unique to this invocation and contains only intermediate build files.
    $resolvedStage = (Resolve-Path -LiteralPath $stage).Path
    if ((Split-Path $resolvedStage) -eq (Resolve-Path -LiteralPath $output).Path) {
        Remove-Item -LiteralPath $resolvedStage -Recurse -Force
    }
}
