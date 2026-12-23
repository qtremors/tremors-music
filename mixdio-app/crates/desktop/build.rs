// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Keep one copy of identical functions whose addresses are never compared.
    if std::env::var("PROFILE").as_deref() == Ok("release")
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        println!("cargo:rustc-link-arg-bins=-Wl,--icf=safe");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=resources/app.rc");
        println!("cargo:rerun-if-changed=../../../assets/Mixdio.ico");
        let version = std::env::var("CARGO_PKG_VERSION").expect("Missing Cargo package version");
        let core_version = version.split(['-', '+']).next().unwrap_or(&version);
        let mut parts = core_version
            .split('.')
            .map(|part| part.parse::<u16>().unwrap_or(0));
        let numeric_version = format!(
            "{},{},{},0",
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        );
        let raw_icon = std::path::Path::new("../../../assets/Mixdio.ico")
            .canonicalize()
            .expect("Could not locate the application icon")
            .to_string_lossy()
            .replace('\\', "/");
        let icon = if let Some(unc) = raw_icon.strip_prefix("//?/UNC/") {
            format!("//{unc}")
        } else {
            raw_icon.trim_start_matches("//?/").to_owned()
        };
        let resource = std::fs::read_to_string("resources/app.rc")
            .expect("Could not read Windows application resources")
            .replace("@VERSION@", &version)
            .replace("@NUMERIC_VERSION@", &numeric_version)
            .replace("@ICON@", &icon);
        let output =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Missing OUT_DIR"))
                .join("app.rc");
        std::fs::write(&output, resource)
            .expect("Could not generate Windows application resources");
        embed_resource::compile(output, embed_resource::NONE)
            .manifest_optional()
            .expect("Could not compile Windows application resources");
    }
}
