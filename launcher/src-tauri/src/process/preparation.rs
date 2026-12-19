use super::*;

pub(super) fn progress(text: &str) -> Option<(u64, u64)> {
    let text = text.trim();
    if let Some(rest) = text
        .strip_prefix("PROGRESS ")
        .or_else(|| text.strip_prefix("WARM_PROGRESS "))
    {
        let (done, total) = rest.split_whitespace().next()?.split_once('/')?;
        let (done, total): (u64, u64) = (done.parse().ok()?, total.parse().ok()?);
        return (total > 0).then_some((done.min(total), total));
    }
    if let Some(rest) = text.strip_prefix("programs ") {
        let (done, total) = rest.trim().split_once(" translated of ")?;
        let (done, total): (u64, u64) = (
            done.parse().ok()?,
            total.split_whitespace().next()?.parse().ok()?,
        );
        return (total > 0).then_some((done.min(total), total));
    }
    None
}

// prepare-shaders can return success without doing useful work. PROGRESS
// includes skips, and Fast and policy exclusions can legitimately make no
// pipelines. Correlate the final stdout report with explicit stderr diagnostics
// in either order, scoped to this child only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Summary {
    pub(super) prepared: u64,
    pub(super) total: u64,
    pub(super) pipelines: u64,
    pub(super) auxiliary: u64,
    pub(super) failed: u64,
}

#[derive(Default)]
pub(super) struct Preparation {
    report: Option<Summary>,
    /// Pipelines confirmed by the unified pipeline stage (`warm N/M pipelines`).
    pub(super) warm_pipelines: Option<u64>,
    warm_failed: u64,
    malformed: bool,
    cache_errors: u64,
    mesh: u64,
    failures: u64,
    pub(super) no_shaders: Option<u64>,
    pub(super) no_pipelines: bool,
    pub(super) rejected_pipeline: bool,
    pub(super) unsupported_mesh: bool,
    pub(super) cache_error: bool,
}

impl Preparation {
    pub(super) fn count(text: &str) -> Option<u64> {
        if text.len() > 20 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse().ok()
    }

    pub(super) fn summary(text: &str) -> Option<Summary> {
        let report = text.strip_prefix("prepared ")?.trim_start();
        if report == "0/0 shaders (no shader containers found)" {
            return Some(Summary {
                prepared: 0,
                total: 0,
                pipelines: 0,
                auxiliary: 0,
                failed: 0,
            });
        }
        let (counts, rest) = report.split_once(" shaders (")?;
        let (prepared, total) = counts.split_once('/')?;
        let (cached, rest) = rest.split_once(" cached, ")?;
        let (translated, rest) = rest.split_once(" newly translated, ")?;
        let (pipelines, rest) = rest.split_once(" pipelines, ")?;
        let rest = rest.strip_suffix(')')?;
        Self::count(cached.trim())?;
        Self::count(translated.trim())?;
        let prepared = Self::count(prepared.trim())?;
        let total = Self::count(total.trim())?;
        let pipelines = Self::count(pipelines.trim())?;
        let (mut auxiliary, mut failed, mut legacy_skipped) = (None, None, None);
        for field in rest.split(',') {
            let field = field.trim();
            let (count, label) = field.split_once(' ')?;
            let count = Self::count(count)?;
            match label.trim() {
                "auxiliary skipped" => {
                    if auxiliary.replace(count).is_some() {
                        return None;
                    }
                }
                "failed" | "unexpected failures" => {
                    if failed.replace(count).is_some() {
                        return None;
                    }
                }
                "skipped" => {
                    if legacy_skipped.replace(count).is_some() {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        let (auxiliary, failed) = match (auxiliary, failed, legacy_skipped) {
            (Some(auxiliary), Some(failed), None) => (auxiliary, failed),
            (None, None, Some(skipped)) => (skipped, 0),
            _ => return None,
        };
        (prepared.checked_add(auxiliary)?.checked_add(failed)? == total)
            .then_some(Summary { prepared, total, pipelines, auxiliary, failed })
    }

    /// Parses `warm N/M pipelines (C cached, D compiled, F failed, S skipped) ...`
    /// from the unified prewarm pipeline stage. Returns (done, cached,
    /// compiled, failed, skipped). Validated pipelines are `cached + compiled`;
    /// skipped entries are clean non-stage skips, not validated pipelines.
    fn warm_summary(text: &str) -> Option<(u64, u64, u64, u64, u64)> {
        let rest = text.strip_prefix("warm ")?.trim_start();
        let (counts, rest) = rest.split_once(" pipelines (")?;
        let (done, total) = counts.split_once('/')?;
        let done = Self::count(done.trim())?;
        Self::count(total.trim())?;
        let (fields, _) = rest.split_once(')')?;
        let mut cached = None;
        let mut compiled = None;
        let mut failed = None;
        let mut skipped = None;
        for part in fields.split(',') {
            let (count, label) = part.trim().split_once(' ')?;
            let count = Self::count(count.trim())?;
            match label.trim() {
                "cached" => cached = Some(count),
                "compiled" => compiled = Some(count),
                "failed" => failed = Some(count),
                "skipped" => skipped = Some(count),
                _ => return None,
            }
        }
        Some((done, cached?, compiled?, failed?, skipped?))
    }

    pub(super) fn observe(&mut self, line: &Line) {
        if line.source == "stdout" {
            if let Some((_done, cached, compiled, failed, _skipped)) = Self::warm_summary(&line.text) {
                self.warm_pipelines = Some(cached.saturating_add(compiled));
                self.warm_failed = failed;
                // The pipeline stage is authoritative; Stage 1 deliberately
                // translates with zero pipelines and must not leave a false
                // "No pipelines confirmed" banner behind.
                self.no_pipelines = false;
            } else if let Some(summary) = Self::summary(&line.text) {
                self.report = Some(summary);
                self.no_shaders = (summary.prepared == 0).then_some(summary.total);
                self.no_pipelines = summary.pipelines == 0 && self.warm_pipelines.is_none();
            } else if line.text.starts_with("prepared ") || line.text.starts_with("warm ") {
                self.malformed = true;
            }
        } else if line.source == "stderr" {
            let Some((count, message)) = line
                .text
                .strip_prefix("Shader preparation: ")
                .and_then(|rest| rest.split_once(' '))
            else {
                return;
            };
            if !count.starts_with('0')
                && let Some(n) = Self::count(count).filter(|n| *n > 0)
            {
                match message {
                    "shader cache errors." => self.cache_errors = n,
                    "mesh pipeline checks unsupported on this device." => self.mesh = n,
                    s if s.starts_with("pipeline checks failed.") => self.failures = n,
                    _ => {}
                }
                self.cache_error |= message == "shader cache errors.";
                self.rejected_pipeline |= message.starts_with("pipeline checks failed.");
                self.unsupported_mesh |=
                    message == "mesh pipeline checks unsupported on this device.";
            }
        }
    }

    pub(super) fn incomplete(&self) -> bool {
        self.cache_error
            || self.no_shaders.is_some()
            || self.report.is_some_and(|report| report.failed > 0)
            || self.warm_failed > 0
            || (self.no_pipelines && (self.rejected_pipeline || self.unsupported_mesh))
    }
}

impl Preparation {
    /// The wrapper may merge stdout and stderr. Only parse exact preparation
    /// records from that combined stream, never crash evidence.
    pub(super) fn combined(&mut self, line: &Line) {
        let source = if line.text.starts_with("Shader preparation: ") {
            "stderr"
        } else if line.text.starts_with("prepared ") || line.text.starts_with("warm ") {
            "stdout"
        } else {
            return;
        };
        if line.source != source {
            self.observe(&Line {
                source,
                text: line.text.clone(),
            });
        }
    }

    pub(super) fn outcome(&self, mode: &str) -> (bool, String) {
        if self.cache_errors > 0 {
            return (
                true,
                format!(
                    "{} shader cache errors. Check free space and write access.",
                    self.cache_errors
                ),
            );
        }
        if self.failures > 0 {
            return (
                true,
                format!("{} pipeline checks failed. See log.", self.failures),
            );
        }
        if self.malformed {
            return (true, "Invalid preparation summary. Check the log.".into());
        }
        if self.warm_failed > 0 {
            return (
                true,
                format!("{} pipeline checks failed. See log.", self.warm_failed),
            );
        }
        let Some(report) = self.report else {
            return (
                true,
                "No preparation summary received. Check the log.".into(),
            );
        };
        if report.total == 0 {
            return (true, "No shaders found. Check the game folder.".into());
        }
        if report.prepared == 0 {
            return (true, "No shaders translated. Check the log.".into());
        }
        let deferred = "Pipelines will compile during play.";
        if report.failed > 0 {
            let detail = if mode == "fast" { deferred } else { "See log." };
            return (
                true,
                format!("{}, {} skipped. {detail}", report.prepared, report.failed),
            );
        }
        let pipelines = self.warm_pipelines.unwrap_or(report.pipelines);
        let skipped_note = if report.auxiliary > 0 {
            format!(
                " {} skipped (auxiliary / non-stage containers).",
                report.auxiliary
            )
        } else {
            String::new()
        };
        if mode == "fast" {
            return (false, format!("Translation complete. {deferred}{skipped_note}"));
        }
        if pipelines == 0 {
            return (true, "No pipelines confirmed. Check the log.".into());
        }
        if self.mesh > 0 {
            return (
                false,
                format!(
                    "Translation complete. {pipelines} pipelines validated. {} mesh pipeline checks unsupported on this device.{skipped_note}",
                    self.mesh
                ),
            );
        }
        (
            false,
            format!(
                "{} shaders prepared. {pipelines} pipelines validated.{skipped_note}",
                report.prepared
            ),
        )
    }
}
