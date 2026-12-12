# F09 · package archive routing fixtures

Small original fixtures for S07.a. They contain the `tests/fixtures/launch-probe`
ELF as `AppRun` or `usr/bin/clock` where an executable is needed.

| File | Expected |
|---|---|
| `portable.tgz` | portable tar (gzip), AppRun, install permitted |
| `portable.txz` | portable tar (xz), AppRun, install permitted |
| `desk-clock-1.2-x86_64-2.txz` | Slackware package, provider unavailable |
| `clock.xbps` | Void Linux XBPS package, provider unavailable |
| `mixed.tar.gz` | conflicting Arch + Slackware metadata, reject |
| `half-plist.tgz` | incomplete XBPS plist pair, reject |
| `late-marker.tgz` | AppRun first, `.PKGINFO` after 2,001 entries; Arch package, reject portable |
| `wrong-codec.tgz` | xz bytes under a `.tgz` name, format mismatch |
| `truncated.tgz` | half a gzip stream, unreadable |

SHA-256:

```text
27497a3800dd47e059c2c2c8473cd7c7189308db0eb8381cf6ea15853cd74e85  portable.tgz
d8379b87e7f17f1ff519cfc6b392af5869c38c43cbdc9bc0929604bb347ba570  portable.txz
664b224e21d9977e9a06320ac49d63f8b999651da6e69ae6bb5f1ee1c0e22674  desk-clock-1.2-x86_64-2.txz
31841ec1270e8b3dc38ad34d304bd5ea70a902c80d7b67734c13779589ddf588  clock.xbps
c7d3fd75326458c46c5b376a3e0b2a89ae59e2c6bf22f253e6ca2e91f7a5cc4e  mixed.tar.gz
815943938179037e712f158ba82b239c61cce148047816f11b1395e1cf62221a  half-plist.tgz
69bb1b86377b40af605929ba8dff7df0f45a10f259f789de7e2e70abd9d5411f  late-marker.tgz
d8379b87e7f17f1ff519cfc6b392af5869c38c43cbdc9bc0929604bb347ba570  wrong-codec.tgz
df4ae304b0a2f9070df6137a14d151e56f9c201df072208db83a3d355d89ef2a  truncated.tgz
```
