#!/usr/bin/env python3
"""Reconstruct GitHub Actions job and step timelines locally from successful run attempts."""
import argparse
from collections import Counter
from datetime import datetime
import hashlib
from html import escape
import json
from pathlib import Path
import re
import subprocess


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", "--paginate", "--slurp", path]))


def second(value):
    return int(datetime.fromisoformat(value.replace("Z", "+00:00")).timestamp())


def interval(item):
    start, end = second(item["started_at"]), second(item["completed_at"])
    if end < start:
        raise ValueError(f"Inverted interval for {item['name']}")
    return dict(name=item["name"], start=start, end=end, seconds=end-start,
                result=item["conclusion"])


def fetch(repo, run_id, attempt):
    route = f"repos/{repo}/actions/runs/{run_id}/attempts/{attempt}"
    run, = api(route)
    if run["conclusion"] != "success" or run["run_attempt"] != attempt:
        raise ValueError(f"Run {run_id} attempt {attempt} must have succeeded")
    jobs = []
    for page in api(route + "/jobs?per_page=100"):
        for item in page["jobs"]:
            if item["conclusion"] == "skipped":
                continue
            if item["conclusion"] != "success" or item["run_attempt"] != attempt:
                raise ValueError(f"Check conclusion and attempt of job {item['id']}")
            steps = [dict(interval(s), number=s["number"]) for s in item["steps"]
                     if s["conclusion"] != "skipped"]
            jobs.append(dict(interval(item), id=item["id"], steps=steps))
    if not jobs:
        raise ValueError(f"No completed jobs for {run_id}")
    start = second(run["run_started_at"] if attempt > 1 else run["created_at"])
    end = max(j["end"] for j in jobs)
    return dict(name=run["name"], id=run_id, attempt=attempt, sha=run["head_sha"],
                start=start, end=end, seconds=end-start, result="success",
                jobs=sorted(jobs, key=lambda j: (j["start"], j["id"])))


def chain(run):
    """Estimate the last-finishing dependencies of the PWQ workflows by job name."""
    portal = "Build the shared hybrid portal"
    server = "Server and worker integration"
    parallel = any(j["name"].endswith(portal) for j in run["jobs"])

    def prerequisite(name, candidate):
        if name == "Publish verified tag":
            return candidate.startswith("Verify all ") or candidate.endswith("Publish both multi-architecture images")
        if name.startswith("Verify all "):
            return candidate.startswith(("Build ", "Test mac", "Prepare shared browser", "Sign Android"))
        if name.endswith("Publish both multi-architecture images"):
            return "images / Build " in candidate or candidate.endswith(server)
        if "images / Build " in name:
            return candidate.endswith(portal if parallel else server)
        if parallel and name.endswith(server):
            return candidate.endswith(portal)
        if name == "Test macOS ARM64":
            return candidate == "Prepare shared browser editor"
        if name == "Sign Android ARM64":
            return candidate == "Build Android ARM64"
        return candidate == "Check version tag on main" and name != candidate

    path = []
    active = max(run["jobs"], key=lambda j: j["end"])
    while active:
        path.append(active["id"])
        active = max((j for j in run["jobs"] if j["id"] not in path
                      and j["end"] <= active["start"] and prerequisite(active["name"], j["name"])),
                     key=lambda j: j["end"], default=None)
    return path[::-1]


def summary(runs):
    if len({r["sha"] for r in runs}) != 1 or len({r["id"] for r in runs}) != len(runs):
        raise ValueError("Supply distinct runs for the same commit")
    jobs = [j for r in runs for j in r["jobs"]]
    start, end = min(r["start"] for r in runs), max(j["end"] for j in jobs)
    active = peak = union = 0
    previous = start
    for instant, delta in sorted((j[key], d) for j in jobs for key, d in (("start", 1), ("end", -1))):
        if active:
            union += instant - previous
        active += delta
        peak = max(active, peak)
        previous = instant
    if end <= start:
        raise ValueError("Workflow is shorter than the timestamp resolution")
    return dict(sha=runs[0]["sha"], start=start, end=end, wall_seconds=end-start,
                job_seconds=sum(j["seconds"] for j in jobs), occupied_seconds=union,
                peak_jobs=peak, estimated_chain=chain(max(runs, key=lambda r: r["end"])))


def digest(key):
    return hashlib.sha256(key.encode()).hexdigest()[:32]


def attributes(pairs):
    return [{"key": key, "value": {"stringValue": str(value)}} for key, value in pairs.items()]


def otlp(repo, runs):
    """Use Collector GitHub receiver ID conventions and disambiguate duplicate step names."""
    spans = []
    for run in runs:
        base = f"{run['id']}{run['attempt']}"
        trace = digest(base + "t")
        root = digest(base + "s")[16:]

        def emit(item, span_id, parent, attrs):
            span = dict(traceId=trace, spanId=span_id, name=item["name"], kind=1,
                        startTimeUnixNano=str(item["start"] * 10**9),
                        endTimeUnixNano=str(item["end"] * 10**9),
                        attributes=attributes(dict(attrs, **{"github.conclusion": item["result"]})),
                        status={"code": 1 if item["result"] == "success" else 2})
            if parent:
                span["parentSpanId"] = parent
            spans.append(span)

        emit(run, root, None, {"cicd.pipeline.run.id": run["id"], "github.run_attempt": run["attempt"],
                              "cicd.pipeline.name": run["name"], "vcs.ref.head.revision": run["sha"]})
        for job in run["jobs"]:
            job_id = digest(f"{job['id']}-j")[16:]
            emit(job, job_id, root, {"cicd.pipeline.task.run.id": job["id"]})
            names = Counter(s["name"] for s in job["steps"])
            for step in job["steps"]:
                name = step["name"]
                key = f"{job['id']}-{name}-s"
                if names[name] > 1:
                    key = f"{job['id']}-{step['number']}-{name}-duplicate"
                emit(step, digest(key)[16:], job_id, {"github.step.number": step["number"]})
    resource = attributes({"service.name": "pwq.actions", "vcs.repository.name": repo,
                           "pwq.trace.source": "reconstructed-github-rest", "pwq.clock.resolution": "1s"})
    return {"resourceSpans": [{"resource": {"attributes": resource},
                               "scopeSpans": [{"scope": {"name": "pwq.profile-actions"}, "spans": spans}]}]}


def duration(seconds):
    minutes, rest = divmod(seconds, 60)
    return f"{minutes}m {rest:02}s" if minutes else f"{rest}s"


def chart(repo, runs, stats):
    """Offline flame chart. Place concurrent jobs on separate tracks of one wall clock."""
    def bar(item, kind):
        x = 100 * (item["start"] - stats["start"]) / stats["wall_seconds"]
        width = 100 * item["seconds"] / stats["wall_seconds"]
        label = escape(item["name"])
        text = re.sub(r"@[0-9a-f]{40}$", "", label) if width >= 5 else ""
        offset = duration(item["start"] - stats["start"])
        return (f'<span class="{kind}" style="left:{x:.4f}%;width:{width:.4f}%" '
                f'title="{label} · +{offset} · {item["seconds"]}s">{text}</span>')

    parts = ["""<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>PWQ · Actions flame chart</title>
<style>
*{box-sizing:border-box}body{margin:20px auto;padding:0 3%;max-width:1600px;font:14px system-ui;
color:#f6ebd9;background:#211720;font-variant-numeric:tabular-nums}
small,p,label,.axis{color:#cebfc3}small{letter-spacing:.1em}h1{font:600 30px Georgia;margin:8px 0}
a{color:#fdd878}header{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between}
aside{display:flex;gap:25px}b{display:block;font-size:20px;color:#fdd878}
label{display:inline-block;margin-bottom:12px;cursor:pointer}input{accent-color:#ffce68}
#focus:checked~.other,#focus:checked~section details:not(.path){display:none}
.row{display:grid;grid-template-columns:minmax(170px,24%) 75px 1fr;align-items:center;gap:8px}
.row>strong{white-space:nowrap;text-overflow:ellipsis;overflow:hidden;font-weight:500}
.row>time{text-align:right}.axis{margin-left:calc(max(170px,24%) + 91px);
display:flex;justify-content:space-between;font-size:12px;margin-bottom:4px}
summary{padding:3px 0;cursor:pointer}summary:hover,details[open]{background:#412d38}
summary strong:before{content:'▸ ';color:#bdaeb3}details[open] strong:before{content:'▾ '}
article{background:#352730;padding:5px 0;font-weight:bold}.path strong,.path time{color:#ffd878}
.track{position:relative;height:32px;background:repeating-linear-gradient(90deg,#ffffff22 0 1px,transparent 1px 20%)}
.track span{position:absolute;display:block;top:0;min-width:1px;height:15px;line-height:15px;
overflow:hidden;text-overflow:ellipsis;white-space:nowrap;border-radius:2px;text-indent:2px;
color:#1f1620;font-size:11px;background:#ada0c7}
.path .job{background:#fdd878}.track .run{background:#c6b7b9}.track .step{top:16px;background:#74bbae;border-right:1px solid #211720}
.track .step:nth-child(even){background:#bde3cf}.track span:hover{background:white!important}
article .track{height:15px}.steps{padding:4px 0 8px 16px;line-height:1.7;overflow-wrap:anywhere}
.steps div{display:grid;grid-template-columns:76px 76px 1fr}.steps time{color:#9cdaca}
@media(max-width:650px){section,.axis{min-width:665px}aside{gap:16px}b{font-size:17px}}
</style><header><div>"""]
    parts.append(f'<small>{escape(repo)} · {escape(stats["sha"][:10])}</small>'
                 '<h1>Actions flame chart</h1></div><aside>')
    for name, value in [("Wall time", duration(stats["wall_seconds"])),
                        ("Total job time", duration(stats["job_seconds"])),
                        ("Peak jobs", stats["peak_jobs"])]:
        parts.append(f'<div>{name}<b>{value}</b></div>')
    parts.append("""</aside></header>
<p>Gold marks the estimated finishing chain. Mint blocks show steps. Expand a job to see its timings.</p>
<input type="checkbox" id="focus"> <label for="focus">Only jobs on the estimated chain</label>
<div class="axis">""")
    parts.extend(f'<span>{duration(round(stats["wall_seconds"]*n/5))}</span>' for n in range(6))
    parts.append('</div>')
    for run in runs:
        link = f'https://github.com/{escape(repo)}/actions/runs/{run["id"]}/attempts/{run["attempt"]}'
        section = "finish" if any(j["id"] in stats["estimated_chain"] for j in run["jobs"]) else "other"
        parts.append(f'<section class="{section}"><article class="row"><strong><a href="{link}">{escape(run["name"])}</a>'
                     f'</strong><time>{duration(run["seconds"])}</time>'
                     f'<div class="track">{bar(run, "run")}</div></article>')
        for job in run["jobs"]:
            path = "path" if job["id"] in stats["estimated_chain"] else "parallel"
            label = escape(job["name"].removeprefix("Server release / ").removeprefix("images / "))
            parts.append(f'<details class="{path}"><summary class="row"><strong title="{label}">{label}'
                         f'</strong><time>{duration(job["seconds"])}</time><div class="track">'
                         f'{bar(job, "job")}')
            parts.extend(bar(step, "step") for step in job["steps"] if step["seconds"])
            parts.append('</div></summary><div class="steps"><div>Start<span>Length</span><span>'
                         f'{escape(job["name"])}</span></div>')
            for step in job["steps"]:
                offset = duration(step["start"] - stats["start"])
                parts.append(f'<div>+{offset}<time>{duration(step["seconds"])}</time>'
                             f'<span>{escape(step["name"])}</span></div>')
            parts.append('</div></details>')
        parts.append('</section>')
    parts.append("""<p>Reconstructed from GitHub Actions timestamps at one-second resolution.
Overlapping jobs count separately in total job time. Gaps include runner and scheduling delays.</p></html>""")
    return "\n".join(parts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", nargs="+", type=int, help="GitHub Actions run IDs on the same commit")
    parser.add_argument("--repo", default="vechs/power-word-quill")
    parser.add_argument("--attempt", type=int, default=1)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", args.repo) or ".." in args.repo:
        parser.error("Expected owner/repository")
    runs = [fetch(args.repo, n, args.attempt) for n in args.runs]
    stats = summary(runs)
    args.output.mkdir(parents=True, exist_ok=True)
    for name, data in [("actions", dict(repo=args.repo, runs=runs, **stats)),
                       ("traces.otlp", otlp(args.repo, runs))]:
        (args.output / (name + ".json")).write_text(json.dumps(data, indent=2)+"\n", encoding="utf-8")
    (args.output / "index.html").write_text(chart(args.repo, runs, stats), encoding="utf-8")
    print(json.dumps(stats, indent=2))


if __name__ == "__main__":
    main()
