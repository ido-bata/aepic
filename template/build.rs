// Generated plugin build script — boilerplate owned by aepic-build.
// All pipeline logic (config codegen, TS bridge, link args) lives in
// `aepic_build::plugin::emit`; do not add build internals here.
fn main() {
    match aepic_build::plugin::emit(std::path::Path::new(".")) {
        Ok(lines) => {
            for line in &lines {
                println!("{line}");
            }
        }
        Err(e) => panic!("{e}"),
    }
}
