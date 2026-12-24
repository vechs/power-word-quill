# Evaluate both install paths against the public Stylix colour interface.
# No running NixOS system or user configuration is needed.
let
  quill = builtins.getFlake ("git+file://" + toString ../..);
  inherit (quill.inputs.nixpkgs) lib;
  check = system: homeManager:
    let
      pkgs = quill.inputs.nixpkgs.legacyPackages.${system};
      module = if homeManager then quill.homeManagerModules.default else quill.nixosModules.default;
      path = if homeManager then [ "home" "packages" ] else [ "environment" "systemPackages" ];
      eval = enable: withStylix: whisperModels: (lib.evalModules {
        specialArgs = { inherit pkgs; };
        modules = [
          module
          {
            options = lib.setAttrByPath path (lib.mkOption {
              type = lib.types.listOf lib.types.package;
              default = [ ];
            });
            config.programs.power-word-quill = { inherit enable whisperModels; };
          }
        ] ++ lib.optional withStylix {
          options.stylix.enable = lib.mkOption { default = true; };
          options.lib.stylix.colors = lib.mkOption {
            default = {
              base00 = "1e1e2e"; base05 = "cdd6f4"; base08 = "f38ba8";
              base0D = "89b4fa"; base0E = "cba6f7";
            };
          };
        };
      }).config;
      packages = enabled: themed: models: lib.getAttrFromPath path (eval enabled themed models);
      styled = builtins.head (packages true true [ ]);
      offline = builtins.head (packages true false [ "medium" "turbo" "large" ]);
      selected = builtins.head (packages true false [ "turbo" ]);
    in
      assert packages false true [ ] == [ ];
      assert (builtins.head (packages true false [ ])).drvPath == quill.packages.${system}.default.drvPath;
      assert offline.drvPath == quill.packages.${system}.all-models.drvPath;
      assert lib.hasInfix "ggml-small.en-" selected.postInstall;
      assert lib.hasInfix "ggml-large-v3-turbo-" selected.postInstall;
      assert !(lib.hasInfix "ggml-medium" selected.postInstall);
      assert !(lib.hasInfix "ggml-large-v3-q5" selected.postInstall);
      assert lib.hasInfix "POWER_WORD_QUILL_BASE16" styled.buildCommand;
      assert lib.hasInfix "89b4fa" styled.buildCommand;
      styled.drvPath;
in
lib.genAttrs [ "aarch64-linux" "x86_64-linux" ] (system: {
  nixos = check system false;
  homeManager = check system true;
})
