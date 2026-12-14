# Security policy

## Project status

LibreCore is experimental and is not suitable for general-purpose web browsing. Its current parser and DOM code are incomplete and have not undergone a security audit.

## Reporting a vulnerability

Please do not publish details of an unpatched vulnerability in a public issue.

Use GitHub's private vulnerability reporting feature for this repository when available. Include:
- A concise description and affected commit or component.
- Reproduction steps or a proof of concept that does not expose real users.
- Impact assessment and any suggested mitigation.

If private reporting is unavailable, contact the repository maintainer privately through GitHub before disclosing technical details publicly.

## Security engineering

Parser and runtime input must be treated as untrusted. Security fixes require regression tests. Network, origin, storage and script isolation are future design requirements and must not be considered implemented until verified.
