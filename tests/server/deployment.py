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
