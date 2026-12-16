use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/mineral");
    println!("cargo:rerun-if-changed=src/mineral/vulkan.cpp");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for shader in ["pane.vert", "showcase.frag", "pane.frag"] {
        let status = Command::new("glslc")
            .current_dir("assets/mineral")
            .args(["--target-env=vulkan1.3", "-O", shader, "-o"])
            .arg(out.join(format!("{shader}.spv")))
            .status()
            .expect("building Mineral Glass requires glslc (shaderc)");
        assert!(status.success(), "could not compile {shader}");
    }
    cc::Build::new().cpp(true).std("c++17").file("src/mineral/vulkan.cpp").compile("asscode_mineral");
    println!("cargo:rustc-link-lib=vulkan");
}
