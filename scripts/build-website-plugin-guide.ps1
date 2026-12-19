#Requires -Version 7
<#
.SYNOPSIS
    Renders the repository's canonical plugin API guide for the static website.
#>
[CmdletBinding()]
param([switch] $Check)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$sdk = Join-Path $repo 'sdk/plugins'
$website = Join-Path $repo 'website'
$output = Join-Path $website 'plugin-api.html'
$article = (ConvertFrom-Markdown -Path (Join-Path $sdk 'README.md')).Html

# Source links in the Git checkout become file paths in the standalone public guide.
$article = [regex]::Replace($article, '<a href="([^"#:/]+(?:/[^"#:]*)?)">(.*?)</a>', {
    param($link)
    $href = [Net.WebUtility]::HtmlDecode($link.Groups[1].Value)
    $source = (Resolve-Path -LiteralPath (Join-Path $sdk $href)).ProviderPath
    $file = [IO.Path]::GetRelativePath($repo, $source).Replace('\', '/')
    $label = $link.Groups[2].Value
    if ($label -eq [IO.Path]::GetFileName($file)) { return "<code>$label</code>" }
    return "$label (<code>$([Net.WebUtility]::HtmlEncode($file))</code>)"
})
$shell = Get-Content -Raw -LiteralPath (Join-Path $website 'plugins.html')
$head = $shell.Substring(0, $shell.IndexOf('    <article class="plugin-overview">'))
$head = $head -replace '<title>.*?</title>', '<title>Plugin authoring guide and API | PeerSpec</title>'
$head = $head -replace '<meta name="description" content="[^"]*">', '<meta name="description" content="Port an existing workflow into PeerSpec. Build, package and install a viewer, connect agent tools and validate proposed edits through the plugin API.">'
$head = $head.Replace('aria-current="page">Docs', 'aria-current="location">Docs')
$head = $head.Replace(' aria-current="page">Plugins in PeerSpec', '>Plugins in PeerSpec')
$referenceLink = '<a href="plugin-api.html">Authoring guide and API</a>'
$sectionNav = @'
<a href="plugin-api.html" aria-current="page">Authoring guide and API</a>
            <ul class="guide-sections" aria-label="Guide sections">
              <li><a href="#build-and-install-a-viewer">Build and install</a></li>
              <li><a href="#manifest">Manifest</a></li>
              <li><a href="#program-extensions">Programs</a></li>
              <li><a href="#agent-commands-and-activation">Agent tools</a></li>
              <li><a href="#messages">Viewer API</a></li>
              <li><a href="#packaging">Packaging</a></li>
            </ul>
'@
$head = $head.Replace($referenceLink, $sectionNav)
$foot = $shell.Substring($shell.IndexOf('    </article>'))
$page = @"
$head    <article>
$article
$foot
"@
$page = $page.Replace("`r`n", "`n").TrimEnd() + "`n"
if ($Check) {
    if (!(Test-Path -LiteralPath $output) -or [IO.File]::ReadAllText($output).Replace("`r`n", "`n") -cne $page) {
        throw 'Run pwsh scripts/build-website-plugin-guide.ps1 to update the public plugin guide.'
    }
} else {
    [IO.File]::WriteAllText($output, $page)
}
