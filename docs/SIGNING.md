# Code signing

BUTTno can be signed on Windows for free through the **SignPath Foundation** open-source program. Trusted macOS signing is not free.

## Current status

- **Windows**: `.github/workflows/signpath-windows.yml` and `.signpath/artifact-configurations/windows-exe.xml` are ready. Until the repository has SignPath organization/project variables and an API token, the workflow uploads an unsigned executable only. The locally built `dist/BUTTno-*-windows-x64.exe` is therefore currently unsigned.
- **macOS**: `scripts/package_dmg.sh` signs the app ad-hoc (`codesign --sign -`) so it runs locally, and verifies the signature. It is not notarized. `docs/SIGNING.md` also describes optional Developer ID/notarization environment variables for a future paid Apple Developer account.

Free, trusted code signing cannot be completed entirely from the command line:

- Windows: a publicly trusted Authenticode certificate requires a CA or a delegated service. **SignPath Foundation** is free for eligible open-source projects, but requires a human application, MFA, and approval. Self-signed certificates do not clear SmartScreen and are not used here.
- macOS: Apple issues Developer ID certificates and notarization tickets only to paid Apple Developer Program members (US$99/year). A free Apple ID cannot sign a distributable macOS app, and there is no Apple equivalent of SignPath Foundation.

## SignPath Foundation setup (Windows)

1. Read the conditions at https://signpath.org/terms.html. BUTTno is MIT-licensed, public, actively maintained, documented, and has prior releases.
2. Enable two-factor authentication on the `legionsa` GitHub account.
3. Apply at https://signpath.org/apply as a **Program** with:
   - Repository: `https://github.com/legionsa/BUTTno`
   - Homepage/download page: `https://github.com/legionsa/BUTTno#download`
   - License: MIT, https://github.com/legionsa/BUTTno/blob/main/LICENSE
   - Privacy policy: `https://github.com/legionsa/BUTTno/blob/main/PRIVACY.md`
   - Code signing policy: `https://github.com/legionsa/BUTTno/blob/main/CODE_SIGNING_POLICY.md`
   - Build workflow: `.github/workflows/signpath-windows.yml`
4. After acceptance, enable MFA in SignPath, install the [SignPath GitHub App](https://github.com/apps/signpath) for the repository, add the predefined **GitHub.com** trusted build system to the organization, and link it to the project.
5. Configure the SignPath project:
   - Project slug: `buttno` (or set `SIGNPATH_PROJECT_SLUG` to your slug)
   - Signing policy slug: `release-signing` with the SignPath Foundation certificate, `@legionsa` as approver, and origin restricted to this workflow and `refs/tags/v*`
   - Artifact configuration slug: `windows-exe`, with this XML from `.signpath/artifact-configurations/windows-exe.xml`:

     ```xml
     <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
       <parameters>
         <parameter name="version" required="true" />
       </parameters>
       <pe-file path="BUTTno-windows-x64.exe" product-name="BUTTno" product-version="${version}">
         <authenticode-sign />
       </pe-file>
     </artifact-configuration>
     ```

   The workflow passes the display version (for example `0.3.6f`) as the `version` parameter, matching the PE `ProductVersion` metadata written by `build.rs`.
6. Create a SignPath API token for a CI user with submitter permission, then set GitHub repository secret/variables:

   ```sh
   gh secret set SIGNPATH_API_TOKEN
   gh variable set SIGNPATH_ORGANIZATION_ID --body "<SignPath organization id>"
   gh variable set SIGNPATH_PROJECT_SLUG --body "buttno"
   gh variable set SIGNPATH_POLICY_SLUG --body "release-signing"
   gh variable set SIGNPATH_ARTIFACT_CONFIG_SLUG --body "windows-exe"
   ```

7. Run **Actions > Build and sign Windows executable**, or tag a release `v<version>`. Approve the SignPath request when prompted. The workflow downloads the signed executable into `signed/`, verifies `Get-AuthenticodeSignature` is `Valid`, writes `SHA256SUMS-windows.txt`, and uploads the `signed-windows-x64` artifact.
8. Use the signed executable as the Windows release asset and update `updates.json`, `SHA256SUMS.txt`, and the README hashes. The signed executable's publisher will show as **SignPath Foundation**.

SignPath requires manual approval for every release, so a release is not fully automatic even after setup.

## macOS signing

`scripts/package_dmg.sh` currently uses ad-hoc signing. To use a paid Apple Developer ID and notarization:

```sh
export MACOS_SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)"
xcrun notarytool store-credentials "buttno-notary" --apple-id "you@example.com" --team-id "TEAMID" --password "app-specific-password"
export MACOS_NOTARY_PROFILE="buttno-notary"
./scripts/package_dmg.sh
```

If `MACOS_SIGN_IDENTITY` is unset, the script keeps ad-hoc signing and users may need **System Settings > Privacy & Security > Open Anyway** (or right-click **Open**) on first launch. Ad-hoc signing also means macOS may treat each new build as a new app for privacy permissions.

## Alternatives considered

| Method | Cost | Trusted publisher on Windows | Notes |
| --- | --- | --- | --- |
| SignPath Foundation | Free | SignPath Foundation | Requires OSS approval, GitHub Actions, MFA, manual approval per release |
| Self-signed certificate | Free | No | Users still see Unknown Publisher and must install the certificate |
| Azure Artifact Signing | ~US$9.99/month | Your organization | Identity validation and paid Azure subscription required |
| Certum Open Source | From €49/year | Open Source Developer + your name | Paid; identity validation; non-commercial OSS only |
| Apple Developer ID + notarization (macOS) | US$99/year | Apple-trusted | Required to remove Gatekeeper warnings for distribution |
