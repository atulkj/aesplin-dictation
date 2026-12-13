# Signs one file with Azure Artifact Signing. Tauri runs this as its
# bundle.windows.signCommand (see .github/workflows/windows.yml) for the app,
# the uninstaller and the installer.
#
# Needs SIGNTOOL_PATH, ARTIFACT_SIGNING_DLIB and ARTIFACT_SIGNING_METADATA
# (set by the workflow's "Set up code signing" step) and AZURE_TENANT_ID,
# AZURE_CLIENT_ID and AZURE_CLIENT_SECRET, which the signing library reads
# directly, so no Azure CLI login is needed.
param([Parameter(Mandatory = $true)][string]$File)

$ErrorActionPreference = 'Stop'
& $env:SIGNTOOL_PATH sign /v /fd SHA256 `
  /tr http://timestamp.acs.microsoft.com /td SHA256 `
  /dlib $env:ARTIFACT_SIGNING_DLIB /dmdf $env:ARTIFACT_SIGNING_METADATA `
  /d "Aesplin Dictation" $File
if ($LASTEXITCODE -ne 0) { throw "signtool failed with exit code $LASTEXITCODE for $File" }
