"""Check the public self-hosting examples offline without a cluster or credentials."""
import configparser
import pathlib
import yaml

root = pathlib.Path(__file__).resolve().parents[2]
deploy = root / "deployment"
kube = deploy / "kubernetes"
downloads = root / "docs/server/examples"

for template in [*kube.glob("*.yaml"), *(deploy / "quadlet").glob("*.container"),
                 deploy / "nixos/pwq.nix", deploy / "replica.env.example"]:
    assert (downloads / template.name).resolve(strict=True) == template.resolve()
    assert f"examples/{template.name}" in (downloads.parent / "replicas.md").read_text()

# The public demo can run in a separate project with no persistent services.
demo_file = deploy / "compose/demo.yaml"
assert (downloads / "demo.yaml").resolve(strict=True) == demo_file.resolve()
assert "examples/demo.yaml" in (downloads.parent / "deploy.md").read_text()
services = yaml.safe_load(demo_file.read_text())["services"]
assert set(services) == {"demo"}
demo = services["demo"]
assert demo["command"] == ["--demo-only"]
assert demo["environment"] == {
    "PWQ_BASE_PATH": "${PWQ_BASE_PATH:-/demo}",
    "PWQ_LISTEN": "0.0.0.0:8700",
    "PWQ_TRUSTED_PROXY_IPS": "${PWQ_TRUSTED_PROXY_IPS:-}",
}
server = yaml.safe_load((deploy / "compose/compose.yaml").read_text())["services"]["server"]
assert server["environment"]["PWQ_PUBLIC_HANDOUTS"] == "${PWQ_PUBLIC_HANDOUTS:-false}"
assert server["environment"]["PWQ_WIZARD_REQUIRE_PLAN"] == "${PWQ_WIZARD_REQUIRE_PLAN:-false}"
packs = yaml.safe_load((deploy / "compose/pf2e.yaml").read_text())["services"]["server"]
assert packs["environment"]["PWQ_PF2E_CACHE"] == "/opt/pwq/packs/pf2e.json"
assert packs["volumes"][0].endswith(":/opt/pwq/packs:ro")
assert (downloads / "pf2e.yaml").resolve(strict=True) == deploy / "compose/pf2e.yaml"
assert server["environment"]["PWQ_BASE_PATH"] == "${PWQ_BASE_PATH:-}"
assert server["environment"]["PWQ_TRUSTED_PROXY_IPS"] == "${PWQ_TRUSTED_PROXY_IPS:-}"
assert demo["ports"] == ["127.0.0.1:8701:8700"]
assert not {"env_file", "volumes", "depends_on", "secrets"} & demo.keys()

# The optional collector shares only a network namespace. It must never
# inherit the server environment, recordings, credentials or published port.
template = deploy / "compose/monitoring.yaml"
assert (downloads / template.name).resolve(strict=True) == template.resolve()
assert "examples/monitoring.yaml" in (downloads.parent / "deploy.md").read_text()
overlay = yaml.safe_load(template.read_text())
assert overlay["services"]["server"] == {"environment": {
    "PWQ_METRICS_LISTEN": "127.0.0.1:8701", "PWQ_CLUSTER_METRICS_SECONDS": "60"}}
collector = overlay["services"]["monitor"]
assert collector["network_mode"] == "service:server"
assert "--web.listen-address=127.0.0.1:9090" in collector["command"]
assert collector["read_only"] and collector["cap_drop"] == ["ALL"]
assert not {"ports", "environment", "env_file", "secrets", "privileged"} & collector.keys()
assert len(collector["volumes"]) == 3
assert collector["volumes"][-1] == "pwq-monitor:/prometheus"
for binding, name in zip(collector["volumes"][:-1], ("prometheus.yaml", "pwq.rules.yaml")):
    assert binding["target"] == "/etc/pwq/" + name
    assert binding["read_only"] and not binding["bind"]["create_host_path"]
    assert (deploy / "monitoring" / name).is_file()

config = yaml.safe_load((kube / "kustomization.yaml").read_text())
assert config["resources"] == ["server.yaml"]
server, service, budget = yaml.safe_load_all((kube / "server.yaml").read_text())
worker = yaml.safe_load((kube / "worker-kubernetes.yaml").read_text())
ingress = yaml.safe_load((kube / "ingress.yaml").read_text())
assert server["spec"]["replicas"] >= 2
assert service["spec"]["type"] == "ClusterIP"
assert service["spec"]["sessionAffinity"] == "None"
spread = server["spec"]["template"]["spec"]["topologySpreadConstraints"]
assert {rule["topologyKey"] for rule in spread} == {"kubernetes.io/hostname", "topology.kubernetes.io/zone"}
assert all(rule["labelSelector"]["matchLabels"] == service["spec"]["selector"] for rule in spread)
scale = yaml.safe_load((kube / "autoscale.yaml").read_text())["spec"]
assert scale["scaleTargetRef"] == {"apiVersion": "apps/v1", "kind": "Deployment", "name": server["metadata"]["name"]}
assert scale["minReplicas"] > budget["spec"]["minAvailable"]
assert scale["minReplicas"] <= server["spec"]["replicas"] <= scale["maxReplicas"]
assert scale["metrics"][0]["resource"]["name"] == "cpu"
assert server["spec"]["template"]["spec"]["containers"][0]["resources"]["requests"]["cpu"]
assert scale["behavior"]["scaleDown"]["policies"][0]["periodSeconds"] >= server["spec"]["template"]["spec"]["terminationGracePeriodSeconds"]
assert service["spec"]["selector"] == budget["spec"]["selector"]["matchLabels"]
assert service["spec"]["selector"] == server["spec"]["selector"]["matchLabels"]
assert service["metadata"]["name"] == ingress["spec"]["rules"][0]["http"]["paths"][0]["backend"]["service"]["name"]
assert ingress["spec"]["tls"][0]["hosts"] == [ingress["spec"]["rules"][0]["host"]]
for deployment in [server, worker]:
    name = deployment["metadata"]["name"]
    pod = deployment["spec"]["template"]["spec"]
    assert pod["securityContext"]["runAsNonRoot"]
    assert pod["automountServiceAccountToken"] is False
    container, = pod["containers"]
    assert container["securityContext"]["readOnlyRootFilesystem"]
    assert container["securityContext"]["allowPrivilegeEscalation"] is False
    assert container["envFrom"] == [{"secretRef": {"name": name}}]
    unit = configparser.ConfigParser(interpolation=None, strict=False)
    unit.read(deploy / "quadlet" / (name + ".container"))
    cfg = unit["Container"]
    assert cfg["Image"] == container["image"] == f"ghcr.io/vechs/{name}:latest"
    assert cfg.getboolean("ReadOnly") and cfg.getboolean("NoNewPrivileges")
    if deployment is worker:
        assert cfg["EnvironmentFile"] == "/etc/pwq/worker.env"
        assert "PublishPort" not in cfg and "ports" not in container
        assert "pwq-server" not in str(pod)
        assert pod["volumes"][0]["persistentVolumeClaim"]["readOnly"]
        continue
    assert cfg["EnvironmentFile"] == "/etc/pwq/server.env"
    assert cfg["PublishPort"] == "127.0.0.1:8700:8700"
    assert container["readinessProbe"]["httpGet"]["path"] == "/ready"
    assert container["livenessProbe"]["httpGet"]["path"] == "/health"
    env = {v["name"]: v for v in container["env"]}
    assert int(env["PWQ_DRAIN_SECONDS"]["value"]) < pod["terminationGracePeriodSeconds"]
    for field in ("PWQ_DATABASE_URL", "PWQ_PUBLIC_ORIGIN", "PWQ_S3_BUCKET"):
        assert env[field]["valueFrom"]["secretKeyRef"] == {"name": name, "key": field}
print("Server and worker templates, downloads, isolation and probes verified")
