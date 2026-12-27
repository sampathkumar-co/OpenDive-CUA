# WFP diagnostic output can contain several root elements. Wrap the
# fragment rather than casting it directly to [xml]. Never print raw
# unrelated host diagnostics or permit DTD/entity resolution.
function Read-WfpXml([string]$Path) {
    $fileInfo = Get-Item -LiteralPath $Path
    if ($fileInfo.Length -gt 134217728) { throw "WFP XML exceeds parser limit: $($fileInfo.Name)" }
    $text = [System.IO.File]::ReadAllText($fileInfo.FullName)
    $text = [regex]::Replace($text, '\A[\uFEFF\s]*<\?xml\s+[^?]*\?>', '')
    $settings = [System.Xml.XmlReaderSettings]::new()
    $settings.DtdProcessing = [System.Xml.DtdProcessing]::Prohibit
    $settings.XmlResolver = $null
    $settings.MaxCharactersInDocument = 134217728
    $inputReader = [System.IO.StringReader]::new('<wfpEvidence>' + $text + '</wfpEvidence>')
    $reader = $null
    try {
        $reader = [System.Xml.XmlReader]::Create($inputReader, $settings)
        $doc = [System.Xml.XmlDocument]::new()
        $doc.XmlResolver = $null
        $doc.Load($reader)
        return ,$doc
    } catch {
        # Suppress the XML text that PowerShell's cast exception would dump.
        throw "Invalid WFP evidence XML in $($fileInfo.Name): $($_.Exception.GetType().Name)"
    } finally {
        if ($null -ne $reader) { $reader.Dispose() }
        $inputReader.Dispose()
    }
}
