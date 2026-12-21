# Vendored: DeepFilterNet v0.5.6

Pinned and vendored per `docs/DECISIONS.md` ADR-003 because the crates.io copy is stale.

| Field | Value |
|---|---|
| Upstream | https://github.com/Rikorose/DeepFilterNet |
| Release | v0.5.6 (2023-08-31) |
| Commit | `978576aa8400552a4ce9730838c635aa30db5e61` |
| Vendored paths | `libDF/` (Rust crate `deep_filter`, lib name `df`), `models/DeepFilterNet3_onnx.tar.gz`, `README.md`, `LICENSE-MIT`, `LICENSE-APACHE` |
| License | Dual MIT / Apache-2.0, including the model weights (see the upstream README license section) |
| Model file | `DeepFilterNet3_onnx.tar.gz`, sha256 `c94d91f70911001c946e0fabb4aa9adc37045f45a03b56008cb0c8244cb63616` |

All file hashes are in `SHA256SUMS`. Do not modify vendored files: if a patch is needed,
record the diff here and update `SHA256SUMS` in the same commit.

Build notes: `default-features = false, features = ["default-model", "tract"]` - pure Rust
(rustfft + tract-onnx), no C toolchain or cmake. The model is embedded with `include_bytes!`
from `models/` at compile time.
