"""Run independent synthetic server fixtures on one runner, after both binaries build."""
from argparse import ArgumentParser
from concurrent.futures import ThreadPoolExecutor, as_completed
import os
from pathlib import Path
import subprocess
import sys
import time

# Start the longer, timer-driven fixtures early. Each script owns its temporary
# PostgreSQL sockets and media directories, and requests ephemeral TCP ports.
SUITES = (
    "plugins", "plugin_provider", "plugin_gateway", "plugin_backups", "plugin_policy", "cluster_metrics", "replicas", "worker", "intelligence", "intelligence_worker", "media", "shared_media", "unversioned_restore", "operations", "dashboard",
    "consistency", "object_reads", "recovery", "failover", "physical_failover", "quorum", "signin", "lifecycle", "smoke", "library",
    "accounts", "campaign_transfers", "workspace_transfers", "invitations", "invitation_mail", "hierarchy", "search", "access", "microphone", "upgrade", "opaque_backup", "recording_inventory",
    "deployment", "replication", "capabilities", "public_handouts", "foundry_relay", "roll_clock", "wizard", "wizard_mcp", "pf2e_cache", "pf2e_policy",
)


def run_suite(name):
    command = [sys.executable, Path(__file__).with_name(name + ".py")]
    if name == "cluster_metrics":
        command.append("--lint")
    start = time.monotonic()
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            text=True, errors="replace")
    return result, time.monotonic() - start


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--jobs", type=int, choices=(1, 2, 3), default=3,
                        help="Use 1 for a serial timing baseline")
    args = parser.parse_args()
    start = time.monotonic()
    timings = []
    failures = []
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        pending = {pool.submit(run_suite, name): name for name in SUITES}
        for future in as_completed(pending):
            name = pending[future]
            result, seconds = future.result()
            if result.returncode:
                failures.append(name)
            status = "FAIL" if result.returncode else "PASS"
            timings.append(f"| {name} | {status} | {seconds:.1f} |")
            print(f"::group::{status} {name} ({seconds:.1f}s)")
            print(result.stdout, end="")
            print("::endgroup::", flush=True)

    total = time.monotonic() - start
    title = f"Server integration ({args.jobs} concurrent, {total:.1f}s elapsed)"
    print(title)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as out:
            print(f"### {title}\n\n| Suite | Result | Seconds |\n|---|---|---:|", file=out)
            print("\n".join(timings), file=out)
    if failures:
        sys.exit("Failed server suites: " + ", ".join(failures))


if __name__ == "__main__":
    main()
