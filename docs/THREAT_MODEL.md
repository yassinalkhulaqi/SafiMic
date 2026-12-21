# SafiMic Threat Model

Status: v1, 2026-12-21. Method: STRIDE over the trust boundaries in `ARCHITECTURE.md`.

## 1. Assets

| Asset | Why it matters |
|---|---|
| Live microphone audio | Private speech; eavesdropping is the core attack |
| Pairing token / certificate key | Imposter desktop app or phone could receive audio |
| User's desktop | Third-party driver + local sockets are privilege-adjacent |
| Phone app and its storage | Exported components could leak audio or tokens |
| Release artifacts | Supply-chain tampering reaches every user |
| User identity/accounts | SafiMic has none; no data to leak by design |

## 2. Trust boundaries

```mermaid
flowchart TB
    subgraph TB1["Boundary 1: local Wi-Fi / USB"]
        PHONE[Phone app] -- "TLS 1.3 + pinned cert" --> DESK[Desktop app]
    end
    subgraph TB2["Boundary 2: desktop OS"]
        DESK --> DRV[Third-party virtual audio driver]
        DESK --> CFG[Config + logs on disk]
    end
    subgraph TB3["Boundary 3: build and distribution"]
        SRC[Source] --> CI[GitHub Actions] --> REL[Release artifacts]
    end
    ATTACKER[LAN attacker] -.-> TB1
    MALAPP[Malicious local app] -.-> TB2
    SUPPLY[Supply-chain attacker] -.-> TB3
```

## 3. Threats and mitigations

### 3.1 Phone link (TB1)

| # | Threat (STRIDE) | Scenario | Mitigation | Residual |
|---|---|---|---|---|
| T1 | Spoofing | Fake desktop server receives the phone audio | Certificate pinned to the QR fingerprint; token check | QR shoulder-surfing (user error) |
| T2 | Spoofing | Fake phone sends audio to the desktop | One-time token from QR; session closes after pairing | Token reuse within its lifetime; rotate per session |
| T3 | Tampering / Info disclosure | Passive sniffing or MITM on Wi-Fi | TLS 1.3, pinned cert; no plaintext mode | None unless the phone cert store is compromised |
| T4 | Replay | Re-sent Opus frames | Monotonic seq numbers per session; session key from TLS | None within TLS |
| T5 | DoS | Flooding the port with connections | Bounded accept queue, handshake timeout, rate limit, max 1 audio session | Resource exhaustion on the desktop remains possible |
| T6 | Info disclosure | mDNS/QR leaks the pairing secret | Token is one-time and short-lived; QR shown only when the user asks | Shoulder surfing |
| T7 | Elevation | Malicious client exploits the receiver parser | Strict bounds-checked parser, fuzzed in CI; no unsafe deserialization | Memory-bug risk, mitigated by Rust + fuzzing |

### 3.2 Desktop and driver (TB2)

| # | Threat | Scenario | Mitigation | Residual |
|---|---|---|---|---|
| T8 | Tampering | Malicious app writes to SafiMic's config or IPC | User-scoped socket/pipe permissions; config validated on load | Same-user malware is out of scope |
| T9 | Tampering | Third-party driver is compromised or outdated | We never bundle silently; the wizard links the official signer; verify signature before use | Driver trust is delegated to its signer |
| T10 | Info disclosure | Audio or logs written to disk unexpectedly | No recording by default; logs contain device names only, never audio; debug recording is opt-in and clearly marked | User-enabled recording is intentional |
| T11 | Elevation | Installer requests unnecessary admin rights | Desktop app runs unprivileged; only driver installation is elevated, through the vendor installer | User consent fatigue |
| T12 | Info disclosure | Before/after monitoring played on speakers | UI warns when the output is a speaker, not headphones | User choice |

### 3.3 Android app

| # | Threat | Scenario | Mitigation | Residual |
|---|---|---|---|---|
| T13 | Elevation | Exported activities/services abused by other apps | No exported components except the launcher; QR scan result validated; explicit intents only | OEM quirks |
| T14 | Info disclosure | Tokens/audio stored insecurely | Token kept in memory only, never logged; no recording by default | Rooted phone |
| T15 | Tampering | Overlay/tap-jacking during pairing | QR shown on the desktop, camera on the phone; no blind taps | Social engineering |
| T16 | Info disclosure | App sends audio or metadata somewhere else | The only destination is the QR-provided desktop address; no analytics SDKs; network-security-config with cleartext disabled; verified by a network-monitor test | Malicious dependency could add egress; `cargo`-equivalent Gradle dependency review |

Note: Android requires the `INTERNET` permission for any LAN socket, so the guarantee is
"no destination except the paired desktop", not "no permission" (ADR-014).

### 3.4 Supply chain (TB3)

| # | Threat | Scenario | Mitigation | Residual |
|---|---|---|---|---|
| T17 | Tampering | Malicious dependency | `cargo audit`, `cargo deny`, pinned `Cargo.lock`, vendored DeepFilterNet, Dependabot | Upstream compromise |
| T18 | Tampering | Secrets in the repo | `gitleaks` in CI; signing material only in GitHub Actions secrets | Human error |
| T19 | Tampering | Tampered release artifact | CI-built artifacts only, checksums published, provenance noted in the release | Account compromise |

## 4. Privacy analysis

- No telemetry, analytics, crash upload or accounts. The only network listener is the phone
  link, bound to the LAN interface while enabled.
- Logs: device names, levels, errors. Never audio content. Retention: last 5 files.
- The phone link carries audio only between the user's own devices.

## 5. Out of scope

- Physical access to the user's unlocked devices.
- Compromised operating system or root/admin-level malware.
- Attacks on the third-party Windows driver's own code (we only consume it).
- Traffic analysis on the LAN (packet sizes are already visible to the network operator).

## 6. Security requirements derived from this model

- SR-1: TLS 1.3 with pinned certificate; no plaintext fallback.
- SR-2: One-time pairing token, rotated per session.
- SR-3: Android manifest: no INTERNET permission, no exported components.
- SR-4: No audio written to disk unless the user enables recording.
- SR-5: Fuzzed link parser; `cargo audit` + `gitleaks` in CI.
- SR-6: Driver installation is guided and signed; never silent.
