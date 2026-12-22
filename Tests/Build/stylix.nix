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
      eval = enable: withStylix: (lib.evalModules {
        specialArgs = { inherit pkgs; };
        modules = [
          module
          {
            options = lib.setAttrByPath path (lib.mkOption {
              type = lib.types.listOf lib.types.package;
              default = [ ];
            });
            config.programs.power-word-quill.enable = enable;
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
      packages = enabled: themed: lib.getAttrFromPath path (eval enabled themed);
      styled = builtins.head (packages true true);
    in
      assert packages false true == [ ];
      assert (builtins.head (packages true false)).drvPath == quill.packages.${system}.default.drvPath;
      assert lib.hasInfix "POWER_WORD_QUILL_BASE16" styled.buildCommand;
      assert lib.hasInfix "89b4fa" styled.buildCommand;
      styled.drvPath;
in
lib.genAttrs [ "aarch64-linux" "x86_64-linux" ] (system: {
  nixos = check system false;
  homeManager = check system true;
})
