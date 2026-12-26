# Import this module from your NixOS configuration. Environment files must be
# provisioned at runtime, outside the Nix store. Uses the Podman OCI backend.
{ config, lib, ... }:
let
  cfg = config.services.powerWordQuill;
  common = {
    user = "10001:10001";
    extraOptions = [ "--read-only" "--cap-drop=ALL" "--security-opt=no-new-privileges" ];
  };
in
{
  options.services.powerWordQuill = {
    enable = lib.mkEnableOption "the PWQ server using external PostgreSQL and S3";
    worker = lib.mkEnableOption "the optional PWQ inference worker";
    imageTag = lib.mkOption {
      type = lib.types.str;
      default = "latest";
      description = "Select the same published release for server and worker.";
    };
  };
  config = lib.mkIf (cfg.enable || cfg.worker) {
    virtualisation.podman.enable = true;
    virtualisation.oci-containers.backend = "podman";
    virtualisation.oci-containers.containers = {
      pwq-server = lib.mkIf cfg.enable (common // {
        image = "ghcr.io/vechs/pwq-server:${cfg.imageTag}";
        ports = [ "127.0.0.1:8700:8700" ];
        environmentFiles = [ "/etc/pwq/server.env" ];
        environment.PWQ_DRAIN_SECONDS = "10";
        extraOptions = common.extraOptions ++ [ "--stop-timeout=105" ];
      });
      pwq-worker = lib.mkIf cfg.worker (common // {
        image = "ghcr.io/vechs/pwq-worker:${cfg.imageTag}";
        environmentFiles = [ "/etc/pwq/worker.env" ];
        volumes = [
          "/srv/pwq/models:/models:ro"
          "/srv/pwq/scratch:/tmp:rw"
        ];
      });
    };
    systemd.tmpfiles.rules = lib.optionals cfg.worker [
      "d /srv/pwq/scratch 0700 10001 10001 -"
    ];
  };
}
