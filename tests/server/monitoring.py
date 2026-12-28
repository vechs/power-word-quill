"""Validate operator downloads and run Prometheus on synthetic samples offline."""

import json
from pathlib import Path
import subprocess
import tempfile
import sys

import yaml

root = Path(__file__).resolve().parents[2]
assets = root / "deployment" / "monitoring"
downloads = root / "docs" / "server" / "examples"
rules_path = assets / "pwq.rules.yaml"
rules = {item["alert"]: item for group in yaml.safe_load(rules_path.read_text())["groups"]
         for item in group["rules"]}


def check_download(name, folder=assets):
    source = folder / name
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
    check_download("smoke.py", assets.parent)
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
        series("pwq_cluster_pending_uploads", one, **base),
        series("pwq_cluster_pending_deletions", "0x14 1x5", **base),
        series("pwq_cluster_jobs", one, **base, state="scheduled"),
        series("pwq_cluster_oldest_queue_seconds", "600x20", **base),
        series("pwq_cluster_intelligence_oldest_queue_seconds", "600x20", **base),
        series("pwq_cluster_intelligence_runs", one, **base, state="running"),
        series("pwq_cluster_intelligence_runs", "0x13 1x6", **base, state="expired"),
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
        series("pwq_cluster_intelligence_oldest_queue_seconds", "601x20", **designated),
        series("pwq_cluster_intelligence_runs", one, **designated, state="expired"),
        series("pwq_cluster_intelligence_runs", one, **designated, state="overdue"),
        series("pwq_cluster_jobs", one, **designated, state="expired"),
        series("pwq_cluster_pending_deletions", one, **designated),
        series("pwq_cluster_stale_uploads", one, **designated),
    ], {
        "PWQListenerDisconnected": [designated], "PWQDatabasePoolFull": [designated],
        "PWQMediaProbeDown": [designated], "PWQReadinessFailing": [dict(designated, reason="storage")],
        "PWQMediaFailures": [dict(designated, operation="purge")],
        "PWQRecordingPressure": [dict(designated, pressure=p) for p in ("high", "full")],
        "PWQRecordingMaintenance": [designated], "PWQDeletionBacklog": [designated],
        "PWQIntelligenceBacklog": [designated],
        "PWQIntelligenceInterrupted": [dict(designated, state=state) for state in ("expired", "overdue")],
        "PWQInferenceBacklog": [designated], "PWQExpiredLeases": [dict(designated, state="expired")],
    })
    scenario([series("up", one, **base), series("pwq_cluster_stale_staged_chunks", one, **base)],
             {"PWQRecordingMaintenance": [base]})
    scenario([series("up", zero, **designated)], {"PWQMetricsUnavailable": [designated]})
    scenario([], {"PWQMetricsUnavailable": [{"job": "pwq"}]})
    for additional in [[], [series("pwq_cluster_sample_up", zero, **designated)]]:
        scenario([series("up", one, **designated), *additional],
                 {"PWQClusterSamplerUnavailable": [designated]})
    host = dict(job="pwq-host", instance="localhost:9100", pwq_volumes="true")
    media = dict(host, kind="media")
    backups = dict(host, kind="backups")
    steady = [series("up", one, **base), series("up", one, **host)]
    fresh = [*steady, series("pwq_volumes_checked_timestamp_seconds", "0+30x20", **host)]
    scenario([*steady, series("pwq_volumes_checked_timestamp_seconds", zero, **host)],
             {"PWQVolumeSamplerMissing": [host]})
    scenario(steady, {"PWQVolumeSamplerMissing": [host]})
    scenario([*fresh, series("pwq_volume_up", one, **media), series("pwq_volume_read_only", zero, **media),
              series("pwq_volume_size_bytes", "100x20", **media),
              series("pwq_volume_available_bytes", "10x20", **media)], {})
    scenario([*fresh, series("pwq_volume_up", zero, **media),
              series("pwq_volume_read_only", one, **backups)],
             {"PWQVolumeUnavailable": [media, backups]})
    scenario([*fresh, series("pwq_volume_size_bytes", "100x20", **media),
              series("pwq_volume_available_bytes", "9x20", **media),
              series("pwq_volume_files", "100x20", **backups),
              series("pwq_volume_files_available", zero, **backups)],
             {"PWQVolumePressure": [media, backups]})
    backup = dict(job="pwq-host", instance="localhost:9100", pwq_backups="true")
    schedule = [series("up", one, **base), series("up", one, **backup)]
    for additional in [[], [series("pwq_backup_verified", zero, **backup)]]:
        scenario([*schedule, *additional], {"PWQBackupUnverified": [backup]})
    schedule.append(series("pwq_backup_verified", one, **backup))
    scenario([*schedule, series("pwq_backup_created_timestamp_seconds", zero, **backup)], {})
    scenario([*schedule, series("pwq_backup_created_timestamp_seconds", "-100000x20", **backup),
              series("pwq_backup_checked_timestamp_seconds", "0+30x20", **backup)],
             {"PWQBackupStale": [backup]})
    assert tested == rules.keys()
    with tempfile.TemporaryDirectory() as temp:
        fixture = Path(temp) / "rules.test.yaml"
        (Path(temp) / rules_path.name).write_bytes(rules_path.read_bytes())
        fixture.write_text(yaml.safe_dump({"rule_files": [rules_path.name], "evaluation_interval": "30s",
                                           "tests": scenarios}))
        subprocess.run(["promtool", "test", "rules", fixture.name], cwd=temp, check=True)


def check_dashboard():
    check_download("pwq-dashboard.json")
    dashboard = json.loads((assets / "pwq-dashboard.json").read_text())
    selector, = dashboard["templating"]["list"]
    assert selector["name"] == "installation" and not selector["multi"] and not selector["includeAll"]
    occupied = set()
    expressions = {}
    queries = {}
    for panel in dashboard["panels"]:
        assert panel["type"] in ("stat", "timeseries")
        assert panel["datasource"] == selector["datasource"]
        box = panel["gridPos"]
        for x in range(box["x"], box["x"] + box["w"]):
            for y in range(box["y"], box["y"] + box["h"]):
                assert 0 <= x < 24 and y >= 0 and (x, y) not in occupied
                occupied.add((x, y))
        for target in panel["targets"]:
            expr = target["expr"]
            assert expr.count('installation="$installation"') == expr.count("{") > 0
            key = f'pwq_test_{panel["id"]}_{target["refId"]}'
            assert key not in expressions
            expressions[key] = expr.replace("$installation", "example")
            queries[panel["title"], target["legendFormat"]] = expressions[key]
    # Validate every query with the Prometheus parser. Check that two replicas
    # reporting the same totals do not double shared capacity, and another
    # installation in this data source cannot change the selected readings.
    inputs = []
    for installation, region, amount in [("example", "east", 100), ("example", "west", 100),
                                         ("other", "east", 999)]:
        labels = dict(job="pwq", installation=installation, region=region)
        inputs.append(series("up", "1x20", **labels))
        inputs.append(series("pwq_cluster_reserved_bytes", f"{amount}x20", **labels))
        inputs.append(series("pwq_event_subscriptions", f"{amount}x20", **labels))
        inputs.append(series("pwq_cluster_intelligence_oldest_queue_seconds", f"{amount}x20", **labels))
    with tempfile.TemporaryDirectory() as temp:
        rules = [{"record": name, "expr": expr} for name, expr in expressions.items()]
        rules_file = Path(temp) / "dashboard.rules.yaml"
        rules_file.write_text(yaml.safe_dump({"groups": [{"name": "dashboard", "rules": rules}]}))
        checks = [{"expr": queries[key], "eval_time": "10m", "exp_samples": [{"labels": "{}", "value": value}]}
                  for key, value in [(("Reachable replicas", "Reachable"), 2),
                                     (("Shared recording reservations", "Reserved"), 100),
                                     (("Oldest intelligence step", "Wait"), 100),
                                     (("Event subscriptions", "Subscriptions"), 200)]]
        fixture = Path(temp) / "dashboard.test.yaml"
        # promtool 2.45 does not inherit evaluation_interval for input samples.
        # Twenty 30-second steps put the last sample at the 10-minute query.
        fixture.write_text(yaml.safe_dump({"rule_files": [rules_file.name], "evaluation_interval": "30s",
                                           "tests": [{"interval": "30s", "input_series": inputs,
                                                      "promql_expr_test": checks}]}))
        subprocess.run(["promtool", "test", "rules", fixture.name], cwd=temp, check=True)


def check_volumes():
    with tempfile.TemporaryDirectory() as temp:
        collector = Path(temp) / "collector"
        collector.mkdir()
        output = collector / "pwq-volumes.prom"
        private = Path(temp) / "private-example"
        private.mkdir()
        media = Path(temp) / "synthetic"
        media.mkdir()
        command = [sys.executable, root / "deployment/host_metrics.py", "--collector", collector, "volumes",
                   "--database", private, "--media", media]

        def run(success):
            result = subprocess.run(command, text=True, capture_output=True, timeout=5)
            assert (result.returncode == 0) == success
            assert temp not in result.stderr + result.stdout
            assert list(collector.iterdir()) == [output]
            assert output.stat().st_mode & 0o777 == 0o640
            body = output.read_text()
            assert temp not in body and private.name not in body
            subprocess.run(["promtool", "check", "metrics"], input=body, text=True, check=True)
            return body

        assert 'pwq_volume_up{kind="media"} 1' in run(True)
        media.rmdir()
        failure = run(False)
        assert 'pwq_volume_up{kind="media"} 0' in failure
        assert 'pwq_volume_size_bytes{kind="media"}' not in failure
        assert 'pwq_volume_available_bytes{kind="database"}' in failure
        media.symlink_to(private)
        run(False)
        media.unlink()
        media.mkdir()
        run(True)
        # Never write through a link to an unrelated file.
        output.unlink()
        target = private / "unrelated"
        target.write_text("preserve")
        output.symlink_to(target)
        assert subprocess.run(command, capture_output=True).returncode != 0
        assert output.is_symlink() and target.read_text() == "preserve"


if __name__ == "__main__":
    test_rules()
    check_dashboard()
    check_volumes()
