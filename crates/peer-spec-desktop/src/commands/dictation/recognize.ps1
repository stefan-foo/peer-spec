# stdin carries the operation and language on separate lines. EOF finishes a recording.
# System.Speech uses an installed in-process recognizer and captures no audio to disk.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$engine = $null
try {
    $operation = [Console]::ReadLine()
    $language = [Console]::ReadLine()
    Add-Type -AssemblyName System.Speech
    # Only use Microsoft's installed desktop dictation engines, including when another vendor
    # has registered a SAPI recognizer for the same language.
    $installed = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers() | Where-Object {
        $_.AdditionalInfo['Vendor'] -eq 'Microsoft' -and $_.AdditionalInfo.ContainsKey('Desktop') -and
        $_.AdditionalInfo.ContainsKey('Dictation')
    }
    $match = $installed | Where-Object { $_.Culture.Name -eq $language } | Select-Object -First 1
    if (-not $match) {
        # Embedded browsers may report en-001 while the offline Windows engine is en-US.
        # Follow the requested language/script family; an explicitly requested script stays exact.
        $parts = $language -split '-'
        $family = $parts[0]
        if ($parts.Count -gt 1 -and $parts[1] -match '^[A-Za-z]{4}$') {
            $family = "$family-$($parts[1])"
        } else {
            try {
                $culture = [Globalization.CultureInfo]::GetCultureInfo($language)
                if ($culture.Parent.Name -match '^[a-z]+-[A-Za-z]{4}$') { $family = $culture.Parent.Name }
            } catch [Globalization.CultureNotFoundException] { }
        }
        $matchesFamily = @($installed | Where-Object {
            $_.Culture.Name -eq $family -or $_.Culture.Name.StartsWith("$family-", [StringComparison]::OrdinalIgnoreCase) -or
            $_.Culture.Parent.Name -eq $family
        })
        $match = $matchesFamily | Where-Object { $_.Culture.Name -eq [Globalization.CultureInfo]::CurrentUICulture.Name } | Select-Object -First 1
        if (-not $match) { $match = $matchesFamily | Select-Object -First 1 }
    }
    if (-not $match) { exit 11 }
    $engine = [System.Speech.Recognition.SpeechRecognitionEngine]::new($match)
    $engine.LoadGrammar([System.Speech.Recognition.DictationGrammar]::new())
    if ($operation -eq 'check') {
        [Console]::Write($match.Culture.Name)
        exit 0
    }
    if ($operation -ne 'record') { exit 13 }
    try { $engine.SetInputToDefaultAudioDevice() } catch { exit 12 }
    Register-ObjectEvent -InputObject $engine -EventName SpeechRecognized -SourceIdentifier 'dictated'
    Register-ObjectEvent -InputObject $engine -EventName RecognizeCompleted -SourceIdentifier 'finished'
    $engine.RecognizeAsync([System.Speech.Recognition.RecognizeMode]::Multiple)
    [void][Console]::ReadLine()
    $engine.RecognizeAsyncStop()
    $completion = Wait-Event -SourceIdentifier 'finished' -Timeout 4
    if (-not $completion -or $completion.SourceEventArgs.Error) { exit 13 }
    $phrases = Get-Event -SourceIdentifier 'dictated' -ErrorAction SilentlyContinue |
        ForEach-Object { $_.SourceEventArgs.Result.Text }
    [Console]::Write(($phrases -join ' '))
} catch {
    exit 13
} finally {
    if ($engine) { $engine.Dispose() }
}
