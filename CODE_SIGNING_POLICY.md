# Code signing policy

Free code signing provided by SignPath.io, certificate by SignPath Foundation.

## Scope

This policy covers the **BUTTno** Windows x64 release executable, `BUTTno-<version>-windows-x64.exe`, built from this repository:

- Repository: https://github.com/legionsa/BUTTno
- Homepage / download page: https://github.com/legionsa/BUTTno#download
- License: MIT (see [LICENSE](LICENSE))
- Signed artifact: Windows x64 PE executable only. The macOS DMG is signed ad-hoc and is not covered by SignPath.

## Team roles

- Committers and reviewers: [@legionsa](https://github.com/legionsa) (repository owner)
- Approvers: [@legionsa](https://github.com/legionsa) (repository owner)

Every team member uses multi-factor authentication for GitHub and SignPath. Changes from people who are not committers require review by a committer before merging.

## Signing process

1. A release commit is tagged `v<version>` in this repository.
2. `.github/workflows/signpath-windows.yml` builds `buttno.exe` on a GitHub-hosted Windows runner from that exact commit with `BUTTNO_PUBLIC_BUILD=1` and `BUTTNO_DISPLAY_VERSION=<version>`.
3. The workflow uploads the unsigned executable as a GitHub Actions artifact and submits a SignPath signing request.
4. An approver reviews and approves the request in SignPath.
5. SignPath signs the executable with the SignPath Foundation certificate. The workflow verifies that the Authenticode signature is valid and publishes the signed executable and its SHA-256 checksum.
6. The signed executable is attached to the GitHub release and its hash is published in `SHA256SUMS.txt` and `updates.json`.

The artifact configuration in `.signpath/artifact-configurations/windows-exe.xml` enforces that the signed file is a PE executable named `BUTTno-windows-x64.exe` with product name `BUTTno` and the requested product version.

## Privacy policy

See [PRIVACY.md](PRIVACY.md). This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it (for example, the streaming server, listener statistics endpoint, update manifest, or song metadata source configured by the user).

## Application status

The SignPath Foundation application requires the repository owner's GitHub and SignPath accounts, MFA, and manual approval. See [docs/SIGNING.md](docs/SIGNING.md) for the setup checklist and current status.
