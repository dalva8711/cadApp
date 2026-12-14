fn main() {
    let mut config = slint_build::CompilerConfiguration::new().with_style("cupertino".into());
    // The a11y probe walks the element tree with ElementHandle, which needs debug info.
    if std::env::var_os("CARGO_FEATURE_A11Y_PROBE").is_some() {
        config = config.with_debug_info(true);
    }
    slint_build::compile_with_config("ui/app.slint", config).expect("slint build failed");
}
