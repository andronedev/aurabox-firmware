//! Gives each program its memory layout.

fn main() {
    let here = std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
    for (program, layout) in [("screen", "small.ld"), ("inputs", "small.ld"), ("speaker", "speaker.ld")] {
        println!("cargo::rustc-link-arg-bin={program}=-T{here}/{layout}");
        println!("cargo::rerun-if-changed={layout}");
    }
}
