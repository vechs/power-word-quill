# GPUI source

`gpui/` contains the workspace manifests, Rust toolchain declaration, license,
README, assets and crates from [zed-industries/gpui at a923622](https://github.com/zed-industries/gpui/tree/a923622dad256b17ee2b95f64d7d847f510754cd).
The upstream files are unmodified. Repository automation and maintainer tools
outside those directories are omitted. The SHA-256 of the [source archive](https://codeload.github.com/zed-industries/gpui/tar.gz/a923622dad256b17ee2b95f64d7d847f510754cd)
is `368de81a05b24884f045c3804d2b83b6029adbeadd6c2a55ebb9884d6200724c`.

`crates/quill/Cargo.toml` selects the local runtime and platform crates. Its
crates.io overrides route [GPUI Kit](https://github.com/longbridge/gpui-kit)'s
`gpui-base` editors and root through the same GPUI and sum tree. Build from
the app manifest. Keep its lockfile and the flake's git dependency
hashes in sync when updating dependencies.
