use super::*;

#[test]
fn shader_preparation_uses_legacy_flags_where_supported() {
    assert_eq!(prepare_args("full"), ["--pipelines"]);
    assert!(prepare_args("fast").is_empty());
    assert_eq!(prepare_args("balanced"), ["--prepare-mode", "balanced"]);
    assert!(unsupported_preparation(
        "error: unexpected argument '--prepare-mode' found"
    ));
    assert!(unsupported_preparation(
        "unrecognized subcommand 'prepare-shaders'"
    ));
    assert!(!unsupported_preparation(
        "prepare-shaders failed to open the cache"
    ));
    assert!(!unsupported_preparation("unexpected argument '--workers'"));
}

#[test]
fn preparation_can_process_every_container_without_preparing_any_shader() {
    let empty = |kind, source, text: &str| {
        let mut d = Diagnostics::default();
        d.observe(
            kind,
            &Line {
                source,
                text: text.into(),
            },
            &text.to_ascii_lowercase(),
        );
        d.preparation.no_shaders
    };
    for (total, report) in [
        (0, "prepared     0/0 shaders (no shader containers found)"),
        (
            2,
            "prepared     0/2 shaders (0 cached, 0 newly translated, 0 pipelines, 2 skipped)",
        ),
    ] {
        assert_eq!(empty(Kind::Shaders, "stdout", report), Some(total));
        assert_eq!(empty(Kind::Shaders, "stderr", report), None);
        assert_eq!(empty(Kind::Play, "stdout", report), None);
    }
    for report in [
        "PROGRESS 0/2",
        "PROGRESS 2/2",
        "prepared     1/2 shaders (0 cached, 1 newly translated, 0 pipelines, 1 skipped)",
        "prepared     2/2 shaders (2 cached, 0 newly translated, 2 pipelines, 0 skipped)",
        "prepared     0/unknown shaders",
        "programs     0 translated of 4",
    ] {
        assert_eq!(empty(Kind::Shaders, "stdout", report), None, "{report}");
    }
}

#[test]
fn expected_auxiliary_skips_complete_without_unexpected_failures() {
    let line = "prepared     25758/25985 shaders (25758 cached, 0 newly translated, 25758 pipelines, 227 auxiliary skipped, 0 failed)";
    let summary = Preparation::summary(line).unwrap();
    assert_eq!(
        (summary.prepared, summary.total, summary.pipelines, summary.auxiliary, summary.failed),
        (25758, 25985, 25758, 227, 0)
    );
    let mut p = Preparation::default();
    p.observe(&Line { source: "stdout", text: line.into() });
    assert!(!p.incomplete());
    let (failed, message) = p.outcome("full");
    assert!(!failed, "{message}");
    assert!(message.contains("25758 shaders prepared"));
    assert!(message.contains("227 skipped"));

    let unsupported_line = "prepared     25752/25985 shaders (0 cached, 25752 newly translated, 25752 pipelines, 224 auxiliary skipped, 9 unsupported, 0 failed)";
    let summary = Preparation::summary(unsupported_line).unwrap();
    assert_eq!(
        (summary.prepared, summary.total, summary.auxiliary, summary.unsupported, summary.failed),
        (25752, 25985, 224, 9, 0)
    );
    let mut p = Preparation::default();
    p.observe(&Line { source: "stdout", text: unsupported_line.into() });
    assert!(!p.incomplete());
    let (failed, message) = p.outcome("fast");
    assert!(!failed, "{message}");
    assert!(message.contains("9 skipped (unsupported shaders)"), "{message}");
    let (failed, message) = p.outcome("full");
    assert!(!failed, "{message}");
    assert!(message.contains("9 skipped (unsupported shaders)"), "{message}");

    let failed_line = "prepared     25758/25985 shaders (25758 cached, 0 newly translated, 25758 pipelines, 226 auxiliary skipped, 1 failed)";
    let summary = Preparation::summary(failed_line).unwrap();
    assert_eq!((summary.auxiliary, summary.failed), (226, 1));
    let mut p = Preparation::default();
    p.observe(&Line { source: "stdout", text: failed_line.into() });
    assert!(!p.incomplete());
    let (failed, message) = p.outcome("full");
    assert!(!failed, "{message}");
    assert!(message.contains("25758 shaders prepared"), "{message}");
    assert!(message.contains("1 failed"), "{message}");

    let legacy = "prepared     1/3 shaders (1 cached, 0 newly translated, 1 pipelines, 2 skipped)";
    let summary = Preparation::summary(legacy).unwrap();
    assert_eq!((summary.prepared, summary.total, summary.auxiliary, summary.failed), (1, 3, 2, 0));
    for invalid in [
        "prepared     25758/25985 shaders (25758 cached, 0 newly translated, 25758 pipelines, 226 auxiliary skipped, 0 failed)",
        "prepared     25758/25985 shaders (25758 cached, 0 newly translated, 25758 pipelines, 227 auxiliary skipped, 1 failed)",
        "prepared     25758/25985 shaders (25758 cached, 0 newly translated, 25758 pipelines, 227 auxiliary skipped, 0 failed, 1 skipped)",
        "prepared     25758/25985 shaders (25758 cached, 0 newly translated, 25758 pipelines, 227 auxiliary skipped, 227 auxiliary skipped, 0 failed)",
        "prepared     25758/25985 shaders (25758 cached, 0 newly translated, 25758 pipelines, 227 auxiliary skipped, 0 unknown)",
        "prepared     25752/25985 shaders (0 cached, 25752 newly translated, 0 pipelines, 224 auxiliary skipped, 9 unsupported, 1 failed)",
        "prepared     25752/25985 shaders (0 cached, 25752 newly translated, 0 pipelines, 224 auxiliary skipped, 9 unsupported, 9 unsupported, 0 failed)",
        "prepared     25752/25985 shaders (0 cached, 25752 newly translated, 0 pipelines, 224 auxiliary skipped, 9 unsupported, 1 skipped)",
    ] {
        assert_eq!(Preparation::summary(invalid), None, "{invalid}");
    }
}

#[test]
fn zero_pipelines_needs_failed_or_unsupported_checks_in_the_same_shader_child() {
    const FAILURE: &str = "Shader preparation: 2 pipeline checks failed. These pipelines may need to compile during play.";
    const UNSUPPORTED: &str =
        "Shader preparation: 1 mesh pipeline checks unsupported on this device.";
    const NONE: &str =
        "prepared     2/2 shaders (2 cached, 0 newly translated, 0 pipelines, 0 skipped)";
    const SKIPPED: &str =
        "prepared     1/2 shaders (0 cached, 1 newly translated, 0 pipelines, 1 skipped)";
    const SOME: &str =
        "prepared     2/2 shaders (2 cached, 0 newly translated, 1 pipelines, 0 skipped)";
    let child = |kind, lines: &[(&'static str, &str)]| {
        let mut diagnostics = Diagnostics::default();
        for &(source, text) in lines {
            diagnostics.observe(
                kind,
                &Line {
                    source,
                    text: text.into(),
                },
                &text.to_ascii_lowercase(),
            );
        }
        diagnostics.preparation
    };
    let shaders = |lines: &[(&'static str, &str)]| child(Kind::Shaders, lines);
    for (report, evidence) in [(NONE, FAILURE), (SKIPPED, UNSUPPORTED), (NONE, UNSUPPORTED)] {
        let lines = [("stdout", report), ("stderr", evidence)];
        let result = shaders(&lines);
        assert!(result.incomplete());
        assert_eq!(result.rejected_pipeline, evidence == FAILURE);
        assert_eq!(result.unsupported_mesh, evidence == UNSUPPORTED);
        assert!(shaders(&[lines[1], lines[0]]).incomplete());
        assert!(!child(Kind::Play, &lines).incomplete());
        assert!(!shaders(&[("stdout", report)]).incomplete());
        assert!(!shaders(&[("stderr", evidence)]).incomplete());
        assert!(!shaders(&[("stderr", report), ("stderr", evidence)]).incomplete());
        assert!(!shaders(&[("stdout", report), ("stdout", evidence)]).incomplete());
        assert!(!shaders(&[("stdout", SOME), ("stderr", evidence)]).incomplete());
    }
    for message in [
        "Shader preparation: 0 mesh pipeline checks unsupported on this device.",
        "Shader preparation: +1 mesh pipeline checks unsupported on this device.",
        "Shader preparation: ? mesh pipeline checks unsupported on this device.",
        "Shader preparation: 1 mesh pipeline checks unsupported on this device. extra",
        "log: Shader preparation: 1 mesh pipeline checks unsupported on this device.",
    ] {
        assert!(!shaders(&[("stdout", NONE), ("stderr", message)]).incomplete());
    }
    assert!(!shaders(&[("stdout", "PROGRESS 2/2"), ("stderr", UNSUPPORTED)]).incomplete());
    for report in [
        "prepared ?/2 shaders (0 cached, 1 newly translated, 0 pipelines, 1 skipped)",
        "prepared 1/2 shaders (0 cached, 1 newly translated, 0 pipelines, 0 skipped)",
        "prepared 1/2 shaders (0 cached, 1 newly translated, 0 pipelines, ",
    ] {
        assert!(
            shaders(&[("stdout", report), ("stderr", UNSUPPORTED)]).incomplete(),
            "{report}"
        );
    }
}

#[test]
fn preparation_detects_unsaved_shaders_even_with_successful_pipelines() {
    let mut diagnostics = Diagnostics::default();
    for (kind, source, text, expected) in [
        (
            Kind::Play,
            "stderr",
            "Shader preparation: 2 shader cache errors.",
            false,
        ),
        (
            Kind::Shaders,
            "stdout",
            "Shader preparation: 2 shader cache errors.",
            false,
        ),
        (
            Kind::Shaders,
            "stderr",
            "Shader preparation: 0 shader cache errors.",
            false,
        ),
        (
            Kind::Shaders,
            "stderr",
            "Shader preparation: ? shader cache errors.",
            false,
        ),
        (
            Kind::Shaders,
            "stderr",
            "Shader preparation: 2 shader cache errors.",
            true,
        ),
        (
            Kind::Shaders,
            "stdout",
            "prepared     2/2 shaders (0 cached, 2 newly translated, 2 pipelines, 0 skipped)",
            true,
        ),
    ] {
        diagnostics.observe(
            kind,
            &Line {
                source,
                text: text.into(),
            },
            &text.to_lowercase(),
        );
        assert_eq!(diagnostics.preparation.incomplete(), expected);
    }
}

#[test]
fn reported_complete_core_log_lines_finish_without_incomplete_preparation() {
    let mut p = Preparation::default();
    for text in [
        "prepared     25752/25985 shaders (0 cached, 25752 newly translated, 0 pipelines, 224 auxiliary skipped, 9 unsupported, 0 failed)",
        "warm         94158/94158 pipelines (94158 cached, 0 compiled, 0 failed, 0 skipped) rate=0.0 PSOs/sec elapsed_ms=12180",
    ] {
        p.observe(&Line { source: "stdout", text: text.into() });
    }
    assert!(!p.incomplete());
    let (failed, message) = p.outcome("full");
    assert!(!failed, "{message}");
    assert!(message.contains("25752 shaders prepared"), "{message}");
    assert!(message.contains("94158 pipelines validated"), "{message}");
    assert!(message.contains("224 skipped (auxiliary / non-stage containers)"), "{message}");
    assert!(message.contains("9 skipped (unsupported shaders)"), "{message}");
}

#[test]
fn stage_one_fast_report_is_completed_by_the_warm_pipeline_summary() {
    let mut p = Preparation::default();
    p.observe(&Line {
        source: "stdout",
        text: "prepared     25758/25985 shaders (0 cached, 25758 newly translated, 0 pipelines, 227 auxiliary skipped, 0 failed)".into(),
    });
    assert!(p.no_pipelines, "stage 1 Fast has no pipelines yet");
    p.observe(&Line {
        source: "stdout",
        text: "warm         104326/104326 pipelines (0 cached, 104321 compiled, 0 failed, 5 skipped) rate=10.0 PSOs/sec elapsed_ms=1200".into(),
    });
    assert!(!p.no_pipelines);
    assert_eq!(p.warm_pipelines, Some(104321));
    assert!(!p.incomplete());
    let (failed, message) = p.outcome("full");
    assert!(!failed, "{message}");
    assert!(message.contains("104321 pipelines validated"), "{message}");
    assert!(message.contains("227 skipped"), "{message}");

    let mut failed_pipeline = Preparation::default();
    failed_pipeline.observe(&Line {
        source: "stdout",
        text: "prepared     2/2 shaders (0 cached, 2 newly translated, 0 pipelines, 0 auxiliary skipped, 0 failed)".into(),
    });
    failed_pipeline.observe(&Line {
        source: "stdout",
        text: "warm         100/100 pipelines (0 cached, 94 compiled, 3 failed, 3 skipped) rate=1.0 PSOs/sec elapsed_ms=10".into(),
    });
    assert_eq!(failed_pipeline.warm_pipelines, Some(94));
    assert!(!failed_pipeline.incomplete());
    let (failed, message) = failed_pipeline.outcome("full");
    assert!(!failed, "{message}");
    assert!(message.contains("94 pipelines validated"), "{message}");
    assert!(message.contains("3 failed"), "{message}");

    let mut all_failed_pipeline = Preparation::default();
    all_failed_pipeline.observe(&Line {
        source: "stdout",
        text: "prepared     2/2 shaders (0 cached, 2 newly translated, 0 pipelines, 0 auxiliary skipped, 0 failed)".into(),
    });
    all_failed_pipeline.observe(&Line {
        source: "stdout",
        text: "warm         100/100 pipelines (0 cached, 0 compiled, 3 failed, 97 skipped) rate=1.0 PSOs/sec elapsed_ms=10".into(),
    });
    assert_eq!(all_failed_pipeline.warm_pipelines, Some(0));
    assert!(all_failed_pipeline.incomplete());
    let (failed, message) = all_failed_pipeline.outcome("full");
    assert!(failed, "{message}");
    assert!(message.contains("3 pipeline checks failed"), "{message}");
}

#[test]
fn malformed_shader_failure_is_a_warning_not_an_incomplete_run() {
    let line = "prepared     10/12 shaders (0 cached, 10 newly translated, 10 pipelines, 1 auxiliary skipped, 0 unsupported, 1 failed)";
    let summary = Preparation::summary(line).unwrap();
    assert_eq!(
        (summary.prepared, summary.total, summary.auxiliary, summary.failed),
        (10, 12, 1, 1)
    );
    let mut p = Preparation::default();
    p.observe(&Line { source: "stdout", text: line.into() });
    assert!(!p.incomplete());
    let (failed, message) = p.outcome("full");
    assert!(!failed, "{message}");
    assert!(message.contains("10 shaders prepared"), "{message}");
    assert!(message.contains("10 pipelines validated"), "{message}");
    assert!(message.contains("1 failed"), "{message}");
}

#[test]
fn missing_shader_summary_falls_back_to_completed_prewarm_stages() {
    let mut p = Preparation::default();
    for text in [
        "PREWARM_MODE complete-core",
        "PREWARM_STAGE 1/3 shaders",
        "PREWARM_STAGE_DONE 1/3 25752 25985 failed=0 unsupported=9",
        "PREWARM_STAGE 2/3 pipelines",
        "warm         94158/94158 pipelines (94158 cached, 0 compiled, 0 failed, 0 skipped) rate=0.0 PSOs/sec elapsed_ms=12180",
        "PREWARM_STAGE_DONE 2/3 94158 94158 failed=0",
        "PREWARM_STAGE 3/3 textures",
        "PREWARM_STAGE_DONE 3/3 89617 89617 failed=0",
        "PREWARM_STATE finished",
    ] {
        p.observe(&Line { source: "stdout", text: text.into() });
    }
    assert!(!p.incomplete());
    let (failed, message) = p.outcome("full");
    assert!(!failed, "{message}");
    assert!(message.contains("25752 shaders prepared"), "{message}");
    assert!(message.contains("94158 pipelines validated"), "{message}");
    assert!(message.contains("224 skipped"), "{message}");
    assert!(message.contains("9 skipped (unsupported shaders)"), "{message}");

    let mut unfinished = Preparation::default();
    for text in [
        "PREWARM_STAGE_DONE 1/3 10 10 failed=0",
        "PREWARM_STAGE_DONE 2/3 10 10 failed=0",
        "warm         10/10 pipelines (10 cached, 0 compiled, 0 failed, 0 skipped)",
        "PREWARM_STAGE_DONE 3/3 10 10 failed=0",
    ] {
        unfinished.observe(&Line { source: "stdout", text: text.into() });
    }
    let (failed, message) = unfinished.outcome("full");
    assert!(failed, "{message}");
    assert!(message.contains("No preparation summary received"), "{message}");

    let mut no_warm_summary = Preparation::default();
    for text in [
        "PREWARM_MODE complete",
        "PREWARM_STAGE_DONE 1/3 10 10 failed=0",
        "PREWARM_STAGE_DONE 2/3 10 10 failed=0",
        "PREWARM_STAGE_DONE 3/3 0 0 failed=0",
        "PREWARM_STATE finished",
    ] {
        no_warm_summary.observe(&Line { source: "stdout", text: text.into() });
    }
    assert!(no_warm_summary.incomplete());
    let (failed, message) = no_warm_summary.outcome("full");
    assert!(failed, "{message}");
    assert!(message.contains("No pipelines confirmed"), "{message}");
}

#[test]
fn essential_pipeline_failures_stay_separate_from_shader_failures() {
    let read = |p: &mut Preparation, source: &'static str, text: &str| {
        p.observe(&Line { source, text: text.into() });
    };
    let mut mixed = Preparation::default();
    read(&mut mixed, "stdout", "PREWARM_MODE essential");
    read(&mut mixed, "stdout", "PREWARM_STAGE 1/3 shaders");
    read(&mut mixed, "stdout", "prepared     10/100 shaders (0 cached, 10 newly translated, 100 pipelines, 89 auxiliary skipped, 0 unsupported, 1 failed)");
    read(&mut mixed, "stdout", "PREWARM_STAGE_DONE 1/3 10 100 failed=21");
    read(&mut mixed, "stderr", "Shader preparation: 20 pipeline checks failed. These pipelines may need to compile during play.");
    read(&mut mixed, "stdout", "PREWARM_STAGE 2/3 pipelines");
    read(&mut mixed, "stdout", "PREWARM_STAGE_DONE 2/3 100 100 failed=0");
    read(&mut mixed, "stdout", "PREWARM_STAGE 3/3 textures");
    read(&mut mixed, "stdout", "PREWARM_STAGE_SKIPPED 3/3 not-requested");
    read(&mut mixed, "stdout", "PREWARM_STAGE_DONE 3/3 0 0 failed=0");
    read(&mut mixed, "stdout", "PREWARM_STATE finished");
    assert!(!mixed.incomplete());
    let (failed, message) = mixed.outcome("balanced");
    assert!(!failed, "{message}");
    assert!(message.contains("10 shaders prepared"), "{message}");
    assert!(message.contains("100 pipelines validated"), "{message}");
    assert!(message.contains("21 failed"), "{message}");

    let mut bad_pipelines = Preparation::default();
    read(&mut bad_pipelines, "stdout", "PREWARM_MODE essential");
    read(&mut bad_pipelines, "stdout", "PREWARM_STAGE 1/3 shaders");
    read(&mut bad_pipelines, "stdout", "prepared     100/100 shaders (0 cached, 100 newly translated, 3 pipelines, 0 auxiliary skipped, 0 unsupported, 0 failed)");
    read(&mut bad_pipelines, "stdout", "PREWARM_STAGE_DONE 1/3 100 100 failed=5");
    read(&mut bad_pipelines, "stderr", "Shader preparation: 5 pipeline checks failed. These pipelines may need to compile during play.");
    read(&mut bad_pipelines, "stdout", "PREWARM_STAGE 2/3 pipelines");
    read(&mut bad_pipelines, "stdout", "PREWARM_STAGE_DONE 2/3 3 3 failed=0");
    read(&mut bad_pipelines, "stdout", "PREWARM_STAGE 3/3 textures");
    read(&mut bad_pipelines, "stdout", "PREWARM_STAGE_SKIPPED 3/3 not-requested");
    read(&mut bad_pipelines, "stdout", "PREWARM_STAGE_DONE 3/3 0 0 failed=0");
    read(&mut bad_pipelines, "stdout", "PREWARM_STATE finished");
    assert!(bad_pipelines.incomplete());
    let (failed, message) = bad_pipelines.outcome("balanced");
    assert!(failed, "{message}");
    assert!(message.contains("Only 3 pipelines validated with 5 failed"), "{message}");
}

#[test]
fn essential_missing_summary_falls_back_to_validated_stage_pipelines() {
    let read = |p: &mut Preparation, source: &'static str, text: &str| {
        p.observe(&Line { source, text: text.into() });
    };
    let mut p = Preparation::default();
    read(&mut p, "stdout", "PREWARM_MODE essential");
    read(&mut p, "stdout", "PREWARM_STAGE 1/3 shaders");
    read(&mut p, "stdout", "PREWARM_STAGE_DONE 1/3 97 100 failed=21");
    read(&mut p, "stderr", "Shader preparation: 20 pipeline checks failed. These pipelines may need to compile during play.");
    read(&mut p, "stdout", "PREWARM_STAGE 2/3 pipelines");
    read(&mut p, "stdout", "PREWARM_STAGE_DONE 2/3 100 100 failed=0");
    read(&mut p, "stdout", "PREWARM_STAGE 3/3 textures");
    read(&mut p, "stdout", "PREWARM_STAGE_SKIPPED 3/3 not-requested");
    read(&mut p, "stdout", "PREWARM_STAGE_DONE 3/3 0 0 failed=0");
    read(&mut p, "stdout", "PREWARM_STATE finished");
    assert!(!p.incomplete());
    let (failed, message) = p.outcome("balanced");
    assert!(!failed, "{message}");
    assert!(message.contains("97 shaders prepared"), "{message}");
    assert!(message.contains("100 pipelines validated"), "{message}");
    assert!(message.contains("2 skipped (auxiliary / non-stage containers)"), "{message}");
    assert!(message.contains("21 failed"), "{message}");

    let mut zero = Preparation::default();
    read(&mut zero, "stdout", "PREWARM_MODE essential");
    read(&mut zero, "stdout", "PREWARM_STAGE 1/3 shaders");
    read(&mut zero, "stdout", "PREWARM_STAGE_DONE 1/3 10 10 failed=0");
    read(&mut zero, "stdout", "PREWARM_STAGE 2/3 pipelines");
    read(&mut zero, "stdout", "PREWARM_STAGE_DONE 2/3 0 0 failed=0");
    read(&mut zero, "stdout", "PREWARM_STAGE 3/3 textures");
    read(&mut zero, "stdout", "PREWARM_STAGE_SKIPPED 3/3 not-requested");
    read(&mut zero, "stdout", "PREWARM_STAGE_DONE 3/3 0 0 failed=0");
    read(&mut zero, "stdout", "PREWARM_STATE finished");
    assert!(zero.incomplete());
    let (failed, message) = zero.outcome("balanced");
    assert!(failed, "{message}");
    assert!(message.contains("No pipelines confirmed"), "{message}");
}

#[test]
fn catastrophic_shader_failure_is_not_ready() {
    let line = "prepared     52/25985 shaders (0 cached, 52 newly translated, 52 pipelines, 29 auxiliary skipped, 0 unsupported, 25904 failed)";
    let mut p = Preparation::default();
    p.observe(&Line { source: "stdout", text: line.into() });
    assert!(p.incomplete());
    let (failed, message) = p.outcome("full");
    assert!(failed, "{message}");
    assert!(message.contains("Only 52 of 25985 shaders prepared"), "{message}");
}

#[test]
fn texture_stage_failures_require_usable_textures_in_complete_core() {
    for (stage3, all_failed) in [
        ("PREWARM_STAGE_DONE 3/3 5 5 failed=1", false),
        ("PREWARM_STAGE_DONE 3/3 5 5 failed=5", true),
    ] {
        let mut p = Preparation::default();
        for text in [
            "PREWARM_MODE complete-core",
            "PREWARM_STAGE 1/3 shaders",
            "PREWARM_STAGE_DONE 1/3 10 10 failed=0",
            "PREWARM_STAGE 2/3 pipelines",
            "warm         10/10 pipelines (10 cached, 0 compiled, 0 failed, 0 skipped)",
            "PREWARM_STAGE_DONE 2/3 10 10 failed=0",
            "PREWARM_STAGE 3/3 textures",
            stage3,
            "PREWARM_STATE finished",
        ] {
            p.observe(&Line { source: "stdout", text: text.into() });
        }
        assert_eq!(p.incomplete(), all_failed);
        let (failed, message) = p.outcome("full");
        assert_eq!(failed, all_failed, "{message}");
        if all_failed {
            assert!(message.contains("Texture prewarm failed"), "{message}");
        } else {
            assert!(message.contains("10 shaders prepared"), "{message}");
            assert!(message.contains("1 failed"), "{message}");
        }
    }
}

#[test]
fn merged_warm_summary_is_recognised_from_combined_output() {
    let mut p = Preparation::default();
    p.observe(&Line {
        source: "stdout",
        text: "prepared     2/2 shaders (0 cached, 2 newly translated, 0 pipelines, 0 auxiliary skipped, 0 failed)".into(),
    });
    let line = Line {
        source: "stderr",
        text: "warm         10/10 pipelines (0 cached, 10 compiled, 0 failed, 0 skipped) rate=1.0 PSOs/sec elapsed_ms=10".into(),
    };
    p.combined(&line);
    assert_eq!(p.warm_pipelines, Some(10));
    assert!(!p.no_pipelines);
    let (failed, message) = p.outcome("full");
    assert!(!failed, "{message}");
}

#[test]
fn shader_progress_accepts_both_cli_formats() {
    assert_eq!(progress("PROGRESS 4/12 compiling"), Some((4, 12)));
    assert_eq!(
        progress("programs     59 translated of 60 (600 IR instructions)"),
        Some((59, 60))
    );
    assert_eq!(progress("PROGRESS 0/0"), None);
    assert_eq!(progress("containers   10 (1 duplicates skipped)"), None);
}

#[test]
fn merged_preparation_stream_preserves_counts_and_warning_priority() {
    let mut p = Preparation::default();
    assert!(p.outcome("full").0);
    let read = |p: &mut Preparation, text: &str| {
        let line = Line {
            source: "stdout",
            text: text.into(),
        };
        p.observe(&line);
        p.combined(&line);
    };
    read(
        &mut p,
        "Shader preparation: 2 mesh pipeline checks unsupported on this device.",
    );
    read(
        &mut p,
        "prepared 100/100 shaders (1 cached, 0 newly translated, 100 pipelines, 0 skipped)",
    );
    assert!(p.outcome("balanced").1.contains("2 mesh"));
    assert!(p.outcome("fast").1.contains("during play"));
    read(
        &mut p,
        "prepared 100/103 shaders (1 cached, 0 newly translated, 100 pipelines, 3 skipped)",
    );
    assert!(p.outcome("full").1.contains("3 skipped"));
    read(&mut p, "Shader preparation: 7 pipeline checks failed.");
    assert!(!p.outcome("full").0);
    assert!(p.outcome("full").1.contains("7 failed"));
    read(&mut p, "Shader preparation: 3 shader cache errors.");
    assert!(p.outcome("full").1.contains("3 shader cache"));
    for invalid in [
        "prepared 2/1 shaders",
        "prepared 0/0 shaders (no shader containers found)",
        "prepared 0/5 shaders (0 cached, 0 newly translated, 0 pipelines, 5 skipped)",
    ] {
        let mut p = Preparation::default();
        read(&mut p, invalid);
        assert!(p.outcome("fast").0);
    }
}

#[test]
fn bounded_reader_drains_oversized_records_under_backpressure() {
    let (send, receive) = mpsc::sync_channel(2);
    let worker = thread::spawn(move || {
        let input = format!("{}\n{}", "x".repeat(1048576), "normal\n".repeat(1000));
        read_lines(input.as_bytes(), "stderr", send);
    });
    assert!(receive.recv().unwrap().text.ends_with("[truncated]"));
    assert_eq!(
        receive.into_iter().filter(|l| l.text == "normal").count(),
        1000
    );
    worker.join().unwrap();
}
