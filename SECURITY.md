# Security Policy

## Supported Versions

Security fixes are provided for the latest minor release line on `main`.

## Reporting a Vulnerability

**Do not open public GitHub issues for suspected security vulnerabilities.**

Report vulnerabilities privately via:

- **GitHub Security Advisories (preferred):** <https://github.com/sorane-dev/font/security/advisories/new>
- **Direct contact:** `security@sorane.dev`

Please include affected version/commit, reproduction input (font/HTML sample), and expected boundary (e.g., input size cap, URL scheme allowlist, or parsing panic safety).

## Response & Disclosure Timeline

- Acknowledgement target: **3 business days**.
- Actively exploited vulnerabilities follow the Sorane EU CRA workflow (**24h** early warning / **72h** notification / **14d** final report) with CSAF 2.0 / OpenVEX publication.

## Supply Chain & Verification

Releases are built with locked dependencies (`--locked`), SHA-pinned GitHub Actions, `cargo-deny` policy checks, and the shared SLSA Build L3 + PQC dual-key workflow (`reusable-slsa-pqc-release.yml`).
