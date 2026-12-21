//! Stage 1 prewarm guard: wrapped stripped console shaders translate through
//! the same public `warm_container` path that offline preparation uses.

fn hex_bytes(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn warm_container_translates_wrapped_stripped_console_shaders() {
    let fixtures = [
        "445842430000000000000000000000000000000001000000ac00000001000000240000004458494c800000000000000000000000000000000000000000000000000000005844415401000000240000000d0000003000000050000000584243480300000038000000000000001401000000000000789c730b0ef66564646060616400033608c5f07edfda7ba460a83638c0259e016340ed6341925340574c2300b21a863141e37e00d8763027",
        "445842430000000000000000000000000000000001000000ae00000001000000240000004458494c820000000000000000000000000000000000000000000000000000005844415401000000240000000d000000300000005200000058424348030000003a000000000000001401000000000000789c730b0ef66564646060616400033608c5f07edfda7ba460a83638c0259e016340ed6341925340574c23c004b51eea0434d0b81f00d8963028",
    ];
    for raw in fixtures {
        let bytes = hex_bytes(raw);
        assert_eq!(
            larp_shader::classify_container(&bytes),
            Ok(larp_shader::ContainerClass::Shader),
            "wrapped stripped console shader must reach Stage 1 translation"
        );
        let translated = larp_gpu::shader_cache::warm_container(&bytes)
            .expect("warm_container translates the stripped console shader");
        assert_eq!(translated.stage, larp_shader::HwStage::Cs);
        assert!(!translated.dxil.is_empty());
    }
}
