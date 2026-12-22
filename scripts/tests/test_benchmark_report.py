"""Synthetic runtime log tests for the benchmark report. Run with unittest."""

from contextlib import redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import benchmark_report


def frame_line(fps, ms, preparing, gpu, draws, dropped=0, making=0, indirect=0):
    return (
        f"{fps:.1f} fps, {ms:.1f} ms/frame ({preparing:.1f} ms preparing: copies 0.4 ms 2.0 MB; "
        f"{gpu:.1f} ms on the GPU; 0.2 ms copying back 1.0 MB), {draws:.0f} draws/frame; "
        f"dropped per frame: {dropped} without a host pipeline ({making} being made), "
        f"{indirect} indirect executions\r\n"
    )


def interval_line(frames, shortest, median, p95, p99, longest, total_us):
    return (
        f"times between presents over {frames} frames: shortest {shortest:.1f} ms, "
        f"median {median:.1f}, 95th percentile {p95:.1f}, 99th {p99:.1f}, longest {longest:.1f}; "
        f"change from one to the next: median 0.5 ms, 95th percentile 1.5, largest 4.0; "
        f"total interval {total_us} us\r\n"
    )


LOG = (
    "2026-12-18T12:00:00.000000Z  INFO larp: koelsch build version=0.8.0 build=abc123\r\n"
    "2026-12-18T12:00:02.000000Z  INFO larp_gpu: " + frame_line(30.0, 33.3, 12.0, 14.0, 120, 3, 1, 7).strip() + "\r\n"
    "2026-12-18T12:00:05.000000Z  INFO larp_gpu: " + interval_line(120, 28.0, 32.0, 40.0, 55.0, 90.0, 3_840_000).strip() + "\r\n"
    "2026-12-18T12:00:10.500000Z  INFO larp_gpu::capture: capture: the first frame of 500 draws or more frame=900 frames 902 and 906 are captured\r\n"
    "2026-12-18T12:00:12.000000Z  INFO larp_gpu: " + frame_line(60.0, 16.7, 4.0, 11.0, 800, 0, 0, 2).strip() + "\r\n"
    "2026-12-18T12:00:16.000000Z  INFO larp_gpu: " + interval_line(240, 15.9, 16.6, 17.8, 22.0, 45.0, 3_984_000).strip() + "\r\n"
    "2026-12-18T12:00:16.000000Z  INFO larp_gpu::cardmem: card memory summary pools=\"Copies 120, Bind 40\" "
    "ram_mb=9000 committed_mb=11000 free_in_layer_heaps_mb=50 card_mb=5200 budget_mb=8192 target_mb=7200 "
    "min_headroom_mb=2992 window_refused=0 budget_refusals_total=0 space_refusals_total=0 "
    "pressure_raises_total=0 pressure_lowerings_total=0\r\n"
    "2026-12-18T12:00:21.000000Z  INFO larp_gpu::cardmem: card memory summary pools=\"Copies 140, Bind 40\" "
    "ram_mb=9200 committed_mb=11200 free_in_layer_heaps_mb=30 card_mb=5480 budget_mb=8192 target_mb=7200 "
    "min_headroom_mb=2712 window_refused=2 budget_refusals_total=2 space_refusals_total=1 "
    "pressure_raises_total=1 pressure_lowerings_total=0\r\n"
)


class BenchmarkReportTests(unittest.TestCase):
    def test_parses_frames_cpu_world_and_vram(self):
        report = benchmark_report.analyze_text(LOG, "run.log")
        self.assertEqual(report["warnings"], [])
        self.assertEqual(report["build"], {"version": "0.8.0", "build": "abc123"})
        self.assertEqual(report["world_entry"]["frame"], 900)
        self.assertEqual(report["world_entry"]["elapsed_seconds"], 10.5)
        self.assertEqual(report["world_entry"]["source"], "capture: first frame of 500 draws or more")
        timing = report["frames"]
        self.assertEqual(timing["reports"], 2)
        self.assertEqual(timing["frames"], 360)
        self.assertEqual(timing["longest_ms"], 90.0)
        self.assertEqual(timing["interval_fps"], round(360 * 1e6 / (3_840_000 + 3_984_000), 2))
        # Steady data starts at the world entry and excludes the loading line.
        steady = report["steady_frames"]
        self.assertEqual(steady["reports"], 1)
        self.assertEqual(steady["interval_fps"], 60.24)
        self.assertEqual(steady["longest_ms"], 45.0)
        frames = report["frame_reports"]
        self.assertEqual(frames["reports"], 2)
        self.assertEqual(frames["preparing_ms"]["max"], 12.0)
        self.assertEqual(frames["draws"]["median"], 460.0)
        steady_frames = report["steady_frame_reports"]
        self.assertEqual(steady_frames["reports"], 1)
        self.assertEqual(steady_frames["gpu_ms"]["median"], 11.0)
        overhead = frames["copy_overhead"]
        self.assertEqual(overhead["copies_ms"]["median"], 0.4)
        self.assertEqual(overhead["copy_back_ms"]["median"], 0.2)
        self.assertEqual(overhead["total_copy_ms"]["median"], 0.6)
        self.assertEqual(overhead["copy_back_to_copies"], 0.5)
        self.assertEqual(overhead["copy_back_exceeds_copies_reports"], 0)
        self.assertEqual(overhead["copies_share_pct"]["mean"], 1.798)
        self.assertEqual(overhead["copy_back_share_pct"]["mean"], 0.899)
        steady_overhead = steady_frames["copy_overhead"]
        self.assertEqual(steady_overhead["copy_back_share_pct"]["median"], 1.198)
        vram = report["vram"]
        self.assertEqual(vram["summaries"], 2)
        self.assertEqual(vram["card_mb_peak"], 5480)
        self.assertEqual(vram["card_mb_low"], 5200)
        self.assertEqual(vram["card_mb_last"], 5480)
        self.assertEqual(vram["card_mb_median"], 5340.0)
        self.assertEqual(vram["budget_mb"], 8192)
        self.assertEqual(vram["min_headroom_mb"], 2712)
        self.assertEqual(vram["pressure_raises_total"], 1)
        self.assertEqual(vram["budget_refusals_total"], 2)
        self.assertEqual(vram["window_refused_total"], 2)
        self.assertEqual(vram["latest"]["pools"], "Copies 140, Bind 40")
        text = benchmark_report.format_text(report)
        self.assertIn("world entry: 10.5 s", text)
        self.assertIn("steady after world entry", text)
        self.assertIn("VRAM (2 summaries)", text)
        self.assertIn("copy overhead: copies", text)
        self.assertIn("copy back/copies 0.50x", text)
        self.assertIn("frame share mean copies 1.8% vs copy back 0.9%", text)
        self.assertIn("steady copy overhead:", text)

    def test_proxy_world_entry_and_missing_data_warnings(self):
        log = (
            "2026-12-18T12:00:00.000000Z INFO larp: " + frame_line(20.0, 50.0, 20.0, 20.0, 100).strip() + "\r\n"
            "2026-12-18T12:00:04.000000Z INFO larp: " + frame_line(60.0, 16.7, 3.0, 10.0, 700).strip() + "\r\n"
        )
        report = benchmark_report.analyze_text(log)
        self.assertEqual(report["world_entry"]["elapsed_seconds"], 4.0)
        self.assertEqual(report["world_entry"]["frame"], None)
        self.assertTrue(report["world_entry"]["source"].startswith("proxy:"))
        self.assertEqual(len(report["warnings"]), 2)
        empty = benchmark_report.analyze_text("nothing here\n")
        self.assertIsNone(empty["frames"])
        self.assertIsNone(empty["vram"])
        self.assertIsNone(empty["world_entry"])
        self.assertIn("not found", benchmark_report.format_text(empty))
        self.assertIn("no card memory summary", benchmark_report.format_text(empty))

    def test_cli_writes_json_for_a_log_file(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "run.log"
            path.write_text(LOG, encoding="utf-8")
            out = io.StringIO()
            with redirect_stdout(out):
                status = benchmark_report.main([str(path), "--json"])
            self.assertEqual(status, 0)
            data = json.loads(out.getvalue())
            self.assertEqual(data["logs"][0]["vram"]["card_mb_peak"], 5480)
            with redirect_stderr(io.StringIO()):
                missing = benchmark_report.main([str(Path(temp) / "missing.log")])
            self.assertEqual(missing, 2)


if __name__ == "__main__":
    unittest.main()
