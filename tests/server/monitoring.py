"""Validate operator downloads and run Prometheus on synthetic samples offline."""

from pathlib import Path
import subprocess
import tempfile

import yaml

root = Path(__file__).resolve().parents[2]
assets = root / "deployment" / "monitoring"
downloads = root / "docs" / "server" / "examples"
rules_path = assets / "pwq.rules.yaml"
rules = {item["alert"]: item for group in yaml.safe_load(rules_path.read_text())["groups"]
         for item in group["rules"]}


def check_download(name):
    source = assets / name
    assert (downloads / name).resolve(strict=True) == source
    assert f"examples/{name}" in (downloads.parent / "monitoring.md").read_text()


def series(name, values, **labels):
    text = ",".join(f'{k}="{v}"' for k, v in labels.items())
    return {"series": name + "{" + text + "}", "values": values}


def expected(alert, labels):
    return {"alertname": alert, "eval_time": "10m", "exp_alerts": [
        {"exp_labels": {**entry, **rules[alert]["labels"]}, "exp_annotations": rules[alert]["annotations"]}
        for entry in labels]}


def test_rules():
    check_download("prometheus.yaml")
    check_download("pwq.rules.yaml")
    subprocess.run(["promtool", "check", "config", assets / "prometheus.yaml"], check=True)
    base = dict(job="pwq", installation="example", region="local", instance="localhost:8701")
    designated = dict(base, pwq_sampler="true")
    scenarios = []
    tested = set()

    def scenario(inputs, failures):
        tested.update(failures)
        scenarios.append({"interval": "30s", "input_series": inputs, "alert_rule_test": [
            expected(name, failures.get(name, [])) for name in rules]})

    # A worker-free, uncapped installation with no S3 probe must be quiet.
    # A past failure or a counter reset alone should not keep an alert active.
    one, zero = "1x20", "0x20"
    scenario([
        series("up", one, **base), series("pwq_media_probe_enabled", zero, **base),
        series("pwq_media_probe_up", zero, **base), series("pwq_draining", one, **base),
        series("pwq_event_listener_up", zero, **base),
        series("pwq_readiness_failures_total", "0+1x20", **base, reason="drain"),
        series("pwq_readiness_failures_total", "0 1x19", **base, reason="schema"),
        series("pwq_media_failures_total", "5x13 0x6", **base, operation="read"),
        series("pwq_db_idle_connections", one, **base),
        series("pwq_db_connections", "8x20", **base), series("pwq_db_max_connections", "8x20", **base),
        series("pwq_cluster_workspaces", one, **base, pressure="unlimited"),
        series("pwq_cluster_workers_recent", zero, **base),
        series("pwq_cluster_jobs", one, **base, state="scheduled"),
        series("pwq_cluster_oldest_queue_seconds", "600x20", **base),
    ], {})
    scenario([
        series("up", one, **designated), series("pwq_cluster_sample_up", one, **designated),
        series("pwq_media_probe_enabled", one, **designated),
        series("pwq_media_probe_up", zero, **designated), series("pwq_draining", zero, **designated),
        series("pwq_event_listener_up", zero, **designated),
        series("pwq_readiness_failures_total", "0+1x20", **designated, reason="storage"),
        series("pwq_media_failures_total", "0x18 1x1", **designated, operation="purge"),
        series("pwq_db_idle_connections", zero, **designated),
        series("pwq_db_connections", "8x20", **designated), series("pwq_db_max_connections", "8x20", **designated),
        series("pwq_cluster_workspaces", one, **designated, pressure="high"),
        series("pwq_cluster_workspaces", one, **designated, pressure="full"),
        series("pwq_cluster_oldest_queue_seconds", "601x20", **designated),
        series("pwq_cluster_jobs", one, **designated, state="expired"),
    ], {
        "PWQListenerDisconnected": [designated], "PWQDatabasePoolFull": [designated],
        "PWQMediaProbeDown": [designated], "PWQReadinessFailing": [dict(designated, reason="storage")],
        "PWQMediaFailures": [dict(designated, operation="purge")],
        "PWQRecordingPressure": [dict(designated, pressure=p) for p in ("high", "full")],
        "PWQInferenceBacklog": [designated], "PWQExpiredLeases": [dict(designated, state="expired")],
    })
    scenario([series("up", zero, **designated)], {"PWQMetricsUnavailable": [designated]})
    scenario([], {"PWQMetricsUnavailable": [{"job": "pwq"}]})
    for additional in [[], [series("pwq_cluster_sample_up", zero, **designated)]]:
        scenario([series("up", one, **designated), *additional],
                 {"PWQClusterSamplerUnavailable": [designated]})
    assert tested == rules.keys()
    with tempfile.TemporaryDirectory() as temp:
        fixture = Path(temp) / "rules.test.yaml"
        (Path(temp) / rules_path.name).write_bytes(rules_path.read_bytes())
        fixture.write_text(yaml.safe_dump({"rule_files": [rules_path.name], "evaluation_interval": "30s",
                                           "tests": scenarios}))
        subprocess.run(["promtool", "test", "rules", fixture.name], cwd=temp, check=True)


if __name__ == "__main__":
    test_rules()
