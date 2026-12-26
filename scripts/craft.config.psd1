# craft.config.psd1 - settings of this repo for scripts\release.ps1.
# Standard: mcp-central-docs\standards\rust-artcraft\CRAFT_START_AND_RELEASE.md
@{
    Name        = 'ocrcraft'
    Display     = 'OCRCraft'
    AppPackage  = 'ocrcraft-app'
    AppBin      = 'ocrcraft-app'
    AppSmoke    = @()
    CliPackage  = 'ocrcraft-mcp'
    CliBin      = 'ocrcraft-mcp'
    CliSmoke    = @('commands', '--json')
    McpArgs     = @('mcp', '--automation-read-root', 'docs', '--automation-write-root', 'target')
    McpSmoke    = @('mcp', '--automation-read-root', 'docs', '--automation-write-root', 'target')
    Installer   = $true
    Mcpb        = $true
    LauncherZip = $true
}
