# Measuring a performance change

Start with the actual regression and a decision criterion. Examples include a frame-time tail, time to interactive startup, or memory retained after a repeated workload. Choose the metric and capture window before looking at results.

## A repeatable comparison

1. Record build IDs and source state, CPU, GPU and driver, RAM, OS, power mode, display, profile, resolution, graphics preset, RT, upscaling, frame generation, cap, VSync, cache state and monitoring method. Compare matching configurations. Use isolated test data.
2. Choose one scene, save fixture, camera path, input script and duration. Verify seat, camera unlock, menu state and input context. Separate loading and first-run compilation from steady play. Keep the same sampler. No concurrent builds or other captures.
3. Warm both builds equally for warm runs. Alternate order across repeats. Aim for at least three valid runs per build and retain each run. For a rare hitch compare total observation time too. Keep raw captures out of Git.
4. Report individual runs and medians with spread. Record the sample count and frame-time p50, p95, p99, maximum and gaps over the chosen thresholds per minute. If reporting 1% low FPS, state the formula. One convention is 1000 divided by the mean of the slowest 1% of frame intervals in milliseconds, rounding the interval count up.
5. Distinguish base, presented and displayed frames. Keep dropped frames and excluded windows visible. A parenthesized overlay estimate does not establish physical scanout. Compare like measurements.

## Runtime report from a log

Set `LARP_LOG_FILE` to an absolute path outside Git for a scored run. The runtime prints frame timing (`times between presents over ...`), a periodic frame line (`... fps, ... ms/frame ...`), the `card memory summary` line, and, with `LARP_CAPTURE_WORLD=1`, the first 500-draw frame. Parse these lines into one report:

```powershell
python -B scripts/benchmark_report.py "$env:USERPROFILE\Desktop\run.log"
python -B scripts/benchmark_report.py "$env:USERPROFILE\Desktop\run.log" --json --output "$env:TEMP\report.json"
```

The report totals frame intervals and gives median, 95th and 99th percentiles and the longest interval from the window reports. It gives CPU preparing, GPU, copy-back and draws from the frame lines. It marks world entry from the capture line, or as a proxy from the first frame line with at least 500 draws/frame when capture is off. It shows steady values after world entry and peak, last, budget, headroom and pressure totals from the card memory summary lines.

Limits: the script reads only logged lines. Turning capture on adds work, so use capture off for scored timings; then world entry is only the proxy. Window percentiles are medians of the logged windows, not a global percentile. Card memory fields are layer counters; they are not total driver or process memory. A missing line creates a warning. The script does not replace the matched A/B method above, and a report from a synthetic log is not a hardware measurement. See [Hardware and ignored runtime checks](hardware-checks.md) for the ignored device and benchmark checks.

## Interpret carefully

Line up timestamps across captures, including time zones and process age. A long interval in GPU wait can reflect missing submissions. CPU busy in a presentation trace can include elapsed time while descheduled. Host counters may overlap. Avoid adding them or diagnosing a cause from coincidence.

For a suspected stall preserve the exact interval and the adjacent frames. Check queue activity, runnable versus blocked time and the relevant call stacks. Record competing explanations and the cheapest test to distinguish them. Report regressions even when average FPS improved. A microbenchmark supports a claim about that workload only.

## Visual regression checks

Keep all screenshot, video and replay capture switches off during scored runs. Separately capture a versioned baseline, an unchanged repeat and the candidate. Match the fixture, camera, input, hardware, settings, pipeline readiness and cache warmth. Save original frames and metadata privately outside Git on the work drive. Use the prologue for repeatable shots and add driving, city or water runs for effects it does not show.

Match several recognizable moments by scene content. Inspect the full frames and local differences for geometry, texture detail, lighting, shadows, reflections and HUD. Compare full-frame metrics and local heatmaps against the unchanged repeat and check that known damage raises a flag. Use aligned sequences for motion, ghosting, water shimmer, camera stutter and Frame Warp edges. Exact replay comparisons still apply to deterministic passes.

Inspect representative images and every flagged region yourself. Record image paths, findings and untested scenes or hardware. A scene mismatch, dropped rendering, uncertain difference or visual regression disqualifies a performance claim. Promote changes only after both the timing and visual checks pass.

Use the command map in AGENTS.md with A and B pointing to independent scored run directories. Supply a review bound to separate A/A/B frames, local 16x16 heatmaps and MP4 clips. Keep the JSON report private. Reject incomplete legs and mismatched settings. Check per-route p99.9 and hitches per minute at 50 and 100 ms even when the mean improves. Include indoor shadows, day and night city routes, fast-drive at 180 km/h and overcast rain. Require shader_misses=0 and inspect motion directly.
