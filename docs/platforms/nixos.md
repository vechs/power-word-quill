# NixOS and Stylix

Use the source checkout on x86-64 or AArch64 NixOS with flakes enabled. The pinned [flake](https://github.com/vechs/power-word-quill/blob/main/flake.nix) builds a native package and wraps the application with its library paths, model and tools. It includes the frame helper and makes the host GPU drivers at `/run/opengl-driver/lib` available to GPUI and Whisper.

The flake supplies AWS-LC for both `nix build` and `nix develop`. No system-wide AWS-LC installation or `OPENSSL_DIR` setting is needed.

```sh
nix run .
# Or build once and launch from the result
nix build .
./result/bin/power-word-quill
# For development
nix develop
cargo test --locked -p power-word-quill
```

For the [browser editor](../development/browser.md), run `./scripts/build.sh web` inside the same shell. Nix supplies the WebAssembly standard library and matching `wasm-bindgen-cli` without rustup.

The running desktop still provides the Wayland socket, fonts, GPU driver, D-Bus session, PipeWire, WirePlumber and a portal backend matching the compositor. Enable `hardware.graphics`, `services.pipewire` and `xdg.portal` in the NixOS configuration if the desktop module hasn't already enabled them. GNOME normally supplies its own portal. On a tiling desktop configure the backend for the actual compositor. If it only advertises display capture, select the screen with the Discord roster visible.

## Stylix

To use your existing [Stylix palette](https://nix-community.github.io/stylix/configuration.html), add this flake as an input named `quill` (for example, `inputs.quill.url = "git+file:///absolute/path/to/power-word-quill";`). Include the module alongside Stylix in your NixOS configuration.

```nix
# In the modules list passed to nixpkgs.lib.nixosSystem
modules = [
  stylix.nixosModules.stylix
  quill.nixosModules.default
  {
    stylix.enable = true;
    programs.power-word-quill.enable = true;
  }
];
```

For Home Manager, use `quill.homeManagerModules.default` with your Home Manager Stylix configuration instead. Rebuild and restart the installed program. **Stylix** appears beside the mode controls in **Settings → Theme** and is the initial choice if you have no saved theme. An explicit theme choice takes precedence. The app uses the supplied background, text, error and accent colours and derives a complementary light or dark mode. Set `programs.power-word-quill.useStylix = false;` to opt out. Standalone `nix run .` uses the built-in palettes.
