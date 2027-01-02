# Plugin library

Use a checklist or reading marker on your own device without signing in. The [plugin library](https://vechs.github.io/power-word-quill/plugins/) lists official and community entries. Install from the app so PWQ can validate the package and keep it available offline.

## Install and manage

1. On desktop open the avatar menu, including **?** when signed out. On Android open the main menu. Choose **Plugin library**.
2. Choose **Install** beside the entry. The bundled catalogue includes **Table checklist**, **Story prompts** and a community example called **Reading marker**. Use **Open** to try one.
3. Save any form fields on this device. A plugin may also put a shortcut in the main navigation, Knowledge or the avatar menu.
4. Use the refresh icon to check the hosted catalogue over HTTPS. Choose **Update** explicitly for an installed package. A failed refresh leaves the last usable copy in place.
5. **Disable** hides its pages and retains settings. **Remove** deletes its local settings after confirmation.

Local settings belong to this app installation and may be visible to another person using the same device profile. Never enter passwords, tokens or other secrets. Local plugins have no access to transcripts, campaigns, account sessions or the network. The library does not synchronise form values. Browser sessions use the operator's [server plugins](../server/plugins.md).

## Submit a plugin

The catalogue currently accepts declarative pages. Start with one object from `plugins/library/packages.json` in the source repository. Give it a unique lowercase ID, publisher, version, short description and one to eight account pages. Use plain information or a form with text, toggle and select fields. Keep the entire UI definition within 32 KiB. Omit inline base64 data and long opaque encoded strings. Catalogue text rejects runs of 128 or more base64 or URL-safe base64 characters. Built-in icons are selected by name. See [reusable components](../server/plugins.md#reuse-a-component).

Submit the source as a pull request with `official` set to `false`. Include the expected form behaviour, authorship and a synthetic preview. The project verifies publisher attribution during review. The **Official** badge is reserved for PWQ. Do not commit image layers, binaries or archives.

To review an OCI handoff, use a trusted checkout of the tools on Linux or macOS. The optional pack step takes a single JSON package object. The submitter supplies the resulting manifest digest separately. The reviewer should compare the digest with the expected one before accepting the returned JSON.

```sh
cargo build --locked -p quill_plugin_library --bin check-library
python3 -B plugins/library/oci.py pack example.json example.oci
python3 -B plugins/library/oci.py scan example.oci --digest "sha256:$EXPECTED_HEX" \
  --checker target/debug/check-library
```

Only use a local, immutable [OCI image layout](https://github.com/opencontainers/image-spec/blob/main/image-layout.md) from a trusted transport. PWQ accepts a single pinned manifest with an empty config and exactly two uncompressed USTAR layers. Each holds one read-only regular file, first `metadata.json`, then `ui.json`. Use the supplied packer to produce canonical JSON, headers and padding. The scanner checks sizes and SHA-256 digests, accounts for every blob and compares complete layer bytes without extracting files. It rejects other media types, path tricks, links, executable modes, overrides, extra files and unrecognised fields. It rechecks the resulting data through the native client validator and sets the community designation. This process does not inspect arbitrary production container images.

Review the returned text, field intent and attribution. A digest identifies bytes and cannot establish authorship or rule out misleading copy. Neither the scanner nor clients execute submitted content. Only the reviewed data belongs in the catalogue. After adding it, regenerate the index and run the same checks used for publication.

```sh
python3 plugins/library/build.py
python3 plugins/library/build.py --check
python3 -B plugins/library/test_oci.py target/debug/check-library
cargo test --locked -p quill_plugin_library
```

The documentation build publishes a static page and `plugins/index.json`. The native build validates the bundled catalogue before embedding it. Each refresh and install validates the catalogue again. Keep IDs and publishers stable and increase the version when the manifest changes. Users can keep their previous version installed.
