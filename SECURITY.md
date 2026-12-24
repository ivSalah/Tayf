# Security Policy

## Privacy & Security Guarantees

- **Zero Telemetry**: Tayf never phones home, collects analytics, or sends background network requests.
- **Opt-In Network Only**:
  - **Wallhaven** connects only when you explicitly browse/search in the Wallhaven tab or click *Test API*.
  - **Update Checker** queries GitHub Releases **only** when you click *Check for updates* in Settings.
- **Encrypted API Keys**: Your optional Wallhaven API key is encrypted at rest using **Windows DPAPI** (`CryptProtectData`), tied to your local Windows user profile, and is never included in exported presets (`tayf-preset.json`).
- **Download Sanitization**: Wallhaven downloads validate HTTPS `wallhaven.cc` / `whvn.cc` hosts, enforce size limits, and sanitize file paths against path traversal.

## Reporting a Vulnerability

If you discover a security issue in Tayf, please open a [GitHub Security Advisory](https://github.com/ivSalah/Tayf/security/advisories/new) on this repository rather than disclosing it publicly in an issue. We will respond promptly and ship a fix as soon as possible.
