fn main(){
    println!("cargo:rerun-if-changed=src/windows_uia.cpp");
    println!("cargo:rerun-if-changed=src/windows_visual.cpp");
    #[cfg(windows)] {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref()==Ok("windows"){
            cc::Build::new().cpp(true).std("c++17").file("src/windows_uia.cpp").compile("opendive_uia");
            for lib in ["ole32","oleaut32","uuid","user32","gdi32"]{println!("cargo:rustc-link-lib={lib}");}
            if std::env::var_os("CARGO_FEATURE_VISUAL_OCR").is_some(){
                println!("cargo:rerun-if-env-changed=WindowsSdkDir");
                println!("cargo:rerun-if-env-changed=WindowsSDKVersion");
                let sdk=std::path::PathBuf::from(std::env::var_os("WindowsSdkDir").expect("visual-ocr requires MSVC SDK environment"));
                let version=std::env::var("WindowsSDKVersion").expect("Windows SDK version");
                let include=sdk.join("Include").join(version.trim_end_matches(['\\','/'])).join("cppwinrt");
                assert!(include.is_dir(),"C++ WinRT SDK headers missing");
                cc::Build::new().cpp(true).std("c++17").flag_if_supported("/EHsc").include(include).file("src/windows_visual.cpp").compile("opendive_visual");
                for lib in ["d3d11","dxgi","dwmapi","windowsapp"]{println!("cargo:rustc-link-lib={lib}");}
            }
        }
    }
}
