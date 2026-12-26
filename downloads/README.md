# Downloads — SafiMic

Installers and the Android APK are published as GitHub Release assets (pre-releases until a
manual test confirms a release). **Do not download binaries from the git tree** — use the
[Releases page](https://github.com/yassinalkhulaqi/SafiMic/releases) (latest pre-release).

Assets published per release:

- `SafiMic_<version>_x64-setup.exe` — Windows 10/11 x64 installer
- `SafiMic_<version>_amd64.deb` — Debian/Ubuntu
- `SafiMic_<version>_amd64.AppImage` — Linux AppImage
- `SafiMic-<tag>.apk` — Android 8.0+ (debug-signed unless release signing secrets are configured)
- `SHA256SUMS` — checksums for every asset

Verify after download:

```sh
sha256sum -c SHA256SUMS
```

The small PNG icons in this folder are README assets (not installers).
See the top-level README for install steps, the signed virtual-audio driver Windows needs,
and the phone pairing guide.
