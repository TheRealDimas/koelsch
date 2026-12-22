"""Build a repeatable CPU, world-entry and VRAM report from a runtime log.

The log is written by the normal runtime through `LARP_LOG_FILE`. This tool
only reads log lines. It does not run the title or measure hardware.

Example:
    python -B scripts/benchmark_report.py "last run.log"
    python -B scripts/benchmark_report.py "last run.log" --json
"""

from __future__ import annotations

import argparse
from datetime import datetime
import json
from pathlib import Path
import re
import statistics
import sys

ANSI = re.compile(r"\x1b\[[0-9;:]*m")
STAMP = re.compile(r"^\s*(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})?)")
INTERVALS = re.compile(
    r"times between presents over (\d+) frames: shortest ([\d.]+) ms, median ([\d.]+), "
    r"95th percentile ([\d.]+), 99th ([\d.]+), longest ([\d.]+); "
    r"change from one to the next: median ([\d.]+) ms, 95th percentile ([\d.]+), "
    r"largest ([\d.]+); total interval (\d+) us"
)
FRAME = re.compile(
    r"([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) ms preparing: copies ([\d.]+) ms "
    r"([\d.]+) MB; ([\d.]+) ms on the GPU; ([\d.]+) ms copying back ([\d.]+) MB\), "
    r"([\d.]+) draws/frame; dropped per frame: ([0-9]+) without a host pipeline "
    r"\(([0-9]+) being made\), ([0-9]+) indirect executions"
)
WORLD_CAPTURE = re.compile(r"capture: the first frame of 500 draws or more")
FIELD = re.compile(r'(?:^|\s)([A-Za-z_][A-Za-z0-9_]*)=("(?:[^"\\]|\\.)*"|[^\s]+)')
BUILD = re.compile(r"(?:koelsch|vodka) build")


def parse_stamp(text):
    """Seconds since the epoch for an ISO log timestamp, or None."""
    match = STAMP.match(text)
    if not match:
        return None
    value = match.group(1).replace("Z", "+00:00")
    try:
        return datetime.fromisoformat(value).timestamp()
    except ValueError:
        return None


def scalar(value):
    if len(value) >= 2 and value[0] == '"' and value[-1] == '"':
        return value[1:-1].replace('\\"', '"')
    try:
        return int(value)
    except ValueError:
        pass
    try:
        return float(value)
    except ValueError:
        return value


def fields(line):
    return {key: scalar(value) for key, value in FIELD.findall(line)}


def summary(values):
    if not values:
        return None
    return {
        "count": len(values),
        "median": round(statistics.median(values), 3),
        "mean": round(statistics.mean(values), 3),
        "max": round(max(values), 3),
    }


def analyze_text(text, name="<log>"):
    """Parse one runtime log text into a report dictionary."""
    lines = [ANSI.sub("", line) for line in text.splitlines()]
    origin = None
    for line in lines:
        stamp = parse_stamp(line)
        if stamp is not None:
            origin = stamp
            break
    intervals = []
    frames = []
    memory = []
    build = None
    world = None
    warnings = []
    for index, line in enumerate(lines):
        stamp = parse_stamp(line)
        elapsed = None if stamp is None or origin is None else round(stamp - origin, 3)
        if BUILD.search(line):
            build = fields(line) or None
            continue
        match = INTERVALS.search(line)
        if match:
            values = [float(match.group(i)) for i in range(2, 10)] + [int(match.group(10))]
            intervals.append({
                "line": index + 1,
                "elapsed_seconds": elapsed,
                "frames": int(match.group(1)),
                "shortest_ms": values[0],
                "median_ms": values[1],
                "p95_ms": values[2],
                "p99_ms": values[3],
                "longest_ms": values[4],
                "change_median_ms": values[5],
                "change_p95_ms": values[6],
                "change_largest_ms": values[7],
                "total_us": values[8],
            })
            continue
        match = FRAME.search(line)
        if match:
            entry = {
                "line": index + 1,
                "elapsed_seconds": elapsed,
                "fps": float(match.group(1)),
                "frame_ms": float(match.group(2)),
                "preparing_ms": float(match.group(3)),
                "copies_ms": float(match.group(4)),
                "copies_mb": float(match.group(5)),
                "gpu_ms": float(match.group(6)),
                "copy_back_ms": float(match.group(7)),
                "copy_back_mb": float(match.group(8)),
                "draws": float(match.group(9)),
                "dropped_no_pipeline": int(match.group(10)),
                "making": int(match.group(11)),
                "indirect": int(match.group(12)),
            }
            frames.append(entry)
            if world is None and entry["draws"] >= 500:
                world = {
                    "line": index + 1,
                    "elapsed_seconds": elapsed,
                    "frame": None,
                    "draws": entry["draws"],
                    "source": "proxy: first frame summary with 500 draws/frame or more",
                }
            continue
        if WORLD_CAPTURE.search(line):
            got = fields(line)
            frame = got.get("frame")
            world = {
                "line": index + 1,
                "elapsed_seconds": elapsed,
                "frame": frame if isinstance(frame, int) else None,
                "draws": None,
                "source": "capture: first frame of 500 draws or more",
            }
            continue
        if "card memory summary" in line:
            got = fields(line)
            if got:
                got["line"] = index + 1
                got["elapsed_seconds"] = elapsed
                memory.append(got)
    if not intervals:
        warnings.append("no frame interval lines found")
    if not frames:
        warnings.append("no frame summary lines found")
    if not memory:
        warnings.append("no card memory summary lines found")
    if world is None:
        warnings.append("no world entry line found; steady play could not be separated")
    steady_frames = []
    if world is not None and world["elapsed_seconds"] is not None:
        steady_frames = [
            entry for entry in frames
            if entry["elapsed_seconds"] is not None
            and entry["elapsed_seconds"] >= world["elapsed_seconds"]
        ]
    steady_intervals = []
    if world is not None and world["elapsed_seconds"] is not None:
        steady_intervals = [
            entry for entry in intervals
            if entry["elapsed_seconds"] is not None
            and entry["elapsed_seconds"] >= world["elapsed_seconds"]
        ]
    result = {
        "log": name,
        "build": build,
        "world_entry": world,
        "frames": frame_timing(intervals),
        "steady_frames": frame_timing(steady_intervals) if steady_intervals else None,
        "frame_reports": frame_summaries(frames),
        "steady_frame_reports": frame_summaries(steady_frames) if steady_frames else None,
        "vram": vram_summaries(memory),
        "warnings": warnings,
    }
    return result


def frame_timing(entries):
    if not entries:
        return None
    total_frames = sum(entry["frames"] for entry in entries)
    total_us = sum(entry["total_us"] for entry in entries)
    return {
        "reports": len(entries),
        "frames": total_frames,
        "seconds": round(total_us / 1e6, 3),
        "interval_fps": round(total_frames * 1e6 / total_us, 2) if total_us else None,
        "shortest_ms": min(entry["shortest_ms"] for entry in entries),
        "window_median_ms": round(statistics.median(entry["median_ms"] for entry in entries), 2),
        "window_p95_ms": round(statistics.median(entry["p95_ms"] for entry in entries), 2),
        "window_p99_ms": round(statistics.median(entry["p99_ms"] for entry in entries), 2),
        "longest_ms": max(entry["longest_ms"] for entry in entries),
        "worst_change_ms": max(entry["change_largest_ms"] for entry in entries),
    }


def copy_overhead(entries):
    """Compare per-frame copy-up time with copy-back time and frame share."""
    if not entries:
        return None
    copies = [entry["copies_ms"] for entry in entries]
    back = [entry["copy_back_ms"] for entry in entries]
    total = [c + b for c, b in zip(copies, back)]
    shares = [
        (entry["copies_ms"] * 100.0 / entry["frame_ms"], entry["copy_back_ms"] * 100.0 / entry["frame_ms"])
        for entry in entries
        if entry["frame_ms"] > 0
    ]
    copy_total = sum(copies)
    back_total = sum(back)
    return {
        "copies_ms": summary(copies),
        "copy_back_ms": summary(back),
        "total_copy_ms": summary(total),
        "copies_share_pct": summary([share[0] for share in shares]),
        "copy_back_share_pct": summary([share[1] for share in shares]),
        "copy_back_to_copies": round(back_total / copy_total, 3) if copy_total > 0 else None,
        "copy_back_exceeds_copies_reports": sum(1 for c, b in zip(copies, back) if b > c),
    }


def frame_summaries(entries):
    if not entries:
        return None
    result = {
        "reports": len(entries),
        "fps": summary([entry["fps"] for entry in entries]),
        "frame_ms": summary([entry["frame_ms"] for entry in entries]),
        "preparing_ms": summary([entry["preparing_ms"] for entry in entries]),
        "copies_ms": summary([entry["copies_ms"] for entry in entries]),
        "copies_mb": summary([entry["copies_mb"] for entry in entries]),
        "gpu_ms": summary([entry["gpu_ms"] for entry in entries]),
        "copy_back_ms": summary([entry["copy_back_ms"] for entry in entries]),
        "copy_back_mb": summary([entry["copy_back_mb"] for entry in entries]),
        "copy_overhead": copy_overhead(entries),
        "draws": summary([entry["draws"] for entry in entries]),
    }
    return result


def number_field(entries, key):
    return [entry[key] for entry in entries if isinstance(entry.get(key), (int, float))]


def vram_summaries(entries):
    if not entries:
        return None
    card = number_field(entries, "card_mb")
    budget = number_field(entries, "budget_mb")
    target = number_field(entries, "target_mb")
    headroom = number_field(entries, "min_headroom_mb")
    raises = number_field(entries, "pressure_raises_total")
    lowerings = number_field(entries, "pressure_lowerings_total")
    refused = number_field(entries, "budget_refusals_total")
    space = number_field(entries, "space_refusals_total")
    window_refused = number_field(entries, "window_refused")
    latest = {key: value for key, value in entries[-1].items() if isinstance(value, (int, float, str))}
    return {
        "summaries": len(entries),
        "card_mb_peak": max(card) if card else None,
        "card_mb_low": min(card) if card else None,
        "card_mb_last": card[-1] if card else None,
        "card_mb_median": round(statistics.median(card), 2) if card else None,
        "budget_mb": max(budget) if budget else None,
        "target_mb": max(target) if target else None,
        "min_headroom_mb": min(headroom) if headroom else None,
        "pressure_raises_total": max(raises) if raises else None,
        "pressure_lowerings_total": max(lowerings) if lowerings else None,
        "budget_refusals_total": max(refused) if refused else None,
        "space_refusals_total": max(space) if space else None,
        "window_refused_total": sum(window_refused) if window_refused else None,
        "latest": latest,
    }


def analyze(path):
    raw = Path(path).read_bytes()
    return analyze_text(raw.decode("utf-8", errors="replace"), str(path))


def ms_summary(item):
    if not item:
        return "-"
    return f"mean/median/max {item['mean']:.1f}/{item['median']:.1f}/{item['max']:.1f} ms"


def copy_overhead_text(overhead):
    if not overhead:
        return "copy overhead: no frame lines"
    ratio = overhead["copy_back_to_copies"]
    ratio_text = f"{ratio:.2f}x" if ratio is not None else "-"
    return (
        f"copy overhead: copies {ms_summary(overhead['copies_ms'])}; "
        f"copy back {ms_summary(overhead['copy_back_ms'])}; "
        f"sum {ms_summary(overhead['total_copy_ms'])}; "
        f"copy back/copies {ratio_text}; "
        f"frame share mean copies {overhead['copies_share_pct']['mean']:.1f}% "
        f"vs copy back {overhead['copy_back_share_pct']['mean']:.1f}%"
    )


def format_text(report):
    lines = [f"Runtime report: {report['log']}"]
    if report["build"]:
        lines.append("  build: " + " ".join(f"{k}={v}" for k, v in report["build"].items()))
    for warning in report["warnings"]:
        lines.append(f"  warning: {warning}")
    timing = report["frames"]
    if timing:
        seconds = timing["seconds"]
        fps = f"{timing['interval_fps']:.1f}" if timing["interval_fps"] is not None else "-"
        lines.append(
            f"  frame timing ({timing['reports']} reports, {timing['frames']} frames, {seconds:.1f} s): "
            f"{fps} fps, shortest {timing['shortest_ms']:.1f} ms, median {timing['window_median_ms']:.1f} ms, "
            f"p95 {timing['window_p95_ms']:.1f} ms, p99 {timing['window_p99_ms']:.1f} ms, "
            f"longest {timing['longest_ms']:.1f} ms, worst change {timing['worst_change_ms']:.1f} ms"
        )
    summaries = report["frame_reports"]
    if summaries:
        lines.append(
            f"  frame lines ({summaries['reports']}, all): median {summaries['fps']['median']:.1f} fps; "
            f"CPU preparing {ms_summary(summaries['preparing_ms'])}; GPU {ms_summary(summaries['gpu_ms'])}; "
            f"copy back {ms_summary(summaries['copy_back_ms'])}; draws/frame median {summaries['draws']['median']:.0f}"
        )
        lines.append("  " + copy_overhead_text(summaries["copy_overhead"]))
    steady = report["steady_frames"]
    steady_summaries = report["steady_frame_reports"]
    if steady and steady_summaries:
        fps = f"{steady['interval_fps']:.1f}" if steady["interval_fps"] is not None else "-"
        lines.append(
            f"  steady after world entry ({steady['reports']} timing reports, {steady_summaries['reports']} frame lines): "
            f"{fps} fps, longest {steady['longest_ms']:.1f} ms, p99 {steady['window_p99_ms']:.1f} ms; "
            f"CPU preparing {ms_summary(steady_summaries['preparing_ms'])}; GPU {ms_summary(steady_summaries['gpu_ms'])}"
        )
        lines.append("  steady " + copy_overhead_text(steady_summaries["copy_overhead"]))
    world = report["world_entry"]
    if world:
        where = "frame {} ".format(world["frame"]) if world["frame"] is not None else ""
        lines.append(
            f"  world entry: {world['elapsed_seconds']} s since first log timestamp "
            f"({where}line {world['line']}; {world['source']})"
        )
    else:
        lines.append("  world entry: not found")
    vram = report["vram"]
    if vram:
        parts = []
        if vram["card_mb_peak"] is not None:
            parts.append(
                f"card {vram['card_mb_low']}..{vram['card_mb_peak']} MB "
                f"(last {vram['card_mb_last']}, median {vram['card_mb_median']})"
            )
        if vram["budget_mb"] is not None:
            parts.append(f"budget {vram['budget_mb']} MB")
        if vram["target_mb"] is not None:
            parts.append(f"target {vram['target_mb']} MB")
        if vram["min_headroom_mb"] is not None:
            parts.append(f"min headroom {vram['min_headroom_mb']} MB")
        if vram["pressure_raises_total"] is not None:
            parts.append(f"pressure raises {vram['pressure_raises_total']}")
        if vram["budget_refusals_total"] is not None:
            parts.append(f"budget refusals {vram['budget_refusals_total']}")
        if vram["space_refusals_total"] is not None:
            parts.append(f"space refusals {vram['space_refusals_total']}")
        lines.append(f"  VRAM ({vram['summaries']} summaries): " + ", ".join(parts))
    else:
        lines.append("  VRAM: no card memory summary lines")
    return "\n".join(lines)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("logs", nargs="+", type=Path, help="runtime log files (LARP_LOG_FILE output)")
    parser.add_argument("--json", action="store_true", help="print JSON instead of text")
    parser.add_argument("--output", type=Path, help="also write the report to this file")
    args = parser.parse_args(argv)
    reports = []
    status = 0
    for path in args.logs:
        try:
            reports.append(analyze(path))
        except OSError as error:
            print(f"cannot read {path}: {error}", file=sys.stderr)
            status = 2
    text = (
        json.dumps({"logs": reports}, indent=2)
        if args.json
        else "\n\n".join(format_text(report) for report in reports)
    )
    if text:
        print(text)
    if args.output is not None and status == 0:
        args.output.write_text(text + "\n", encoding="utf-8")
    return status


if __name__ == "__main__":
    raise SystemExit(main())
