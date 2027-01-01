fn main() {
    services();
    let schemas = [
        "ra2yrproto/core.proto",
        "ra2yrproto/commands_yr.proto",
        "ra2yrproto/ra2yr.proto",
    ];
    for schema in &schemas {
        println!("cargo:rerun-if-changed={schema}");
    }
    println!("cargo:rerun-if-env-changed=PROTOC");
    println!("cargo:rerun-if-env-changed=PROTOC_INCLUDE");
    prost_build::Config::new()
        .enable_type_names()
        .compile_protos(&schemas, &["."])
        .unwrap();
    println!("cargo:rerun-if-changed=ra2yrproto");
}

// Compile only the platform-independent policy kernels supplied with this port.
fn services() {
    use std::process::Command;
    for name in [
        "arena_services.cpp",
        "miner_core.hpp",
        "primary_factory_policy.hpp",
        "sell_prediction.hpp",
    ] {
        println!("cargo:rerun-if-changed=../native/{name}");
    }
    for name in ["CXX", "AR"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let obj = out.join("arena_services.o");
    let compiler = std::env::var_os("CXX").unwrap_or_else(|| "g++".into());
    let archive = std::env::var_os("AR").unwrap_or_else(|| "ar".into());
    let compile = Command::new(compiler)
        .args([
            "-std=c++20",
            "-O2",
            "-fPIC",
            "-ffp-contract=off",
            "-c",
            "../native/arena_services.cpp",
            "-o",
        ])
        .arg(&obj)
        .status()
        .expect("C++ compiler unavailable");
    assert!(compile.success(), "service kernel compile failed");
    let ar = Command::new(archive)
        .arg("crs")
        .arg(out.join("libarena_services.a"))
        .arg(obj)
        .status()
        .expect("ar unavailable");
    assert!(ar.success(), "service archive failed");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=arena_services");
    println!("cargo:rustc-link-lib=dylib=stdc++");
}
