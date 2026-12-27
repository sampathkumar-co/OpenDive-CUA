fn main(){
    println!("cargo:rerun-if-changed=src/windows_uia.cpp");
    println!("cargo:rerun-if-changed=src/windows_apps.cpp");
    println!("cargo:rerun-if-changed=src/windows_visual.cpp");
    println!("cargo:rerun-if-changed=src/windows_aec.cpp");
    println!("cargo:rerun-if-changed=src/windows_front.h");
    #[cfg(windows)] {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref()==Ok("windows"){
            cc::Build::new().cpp(true).std("c++17").file("src/windows_uia.cpp").compile("opendive_uia");
            cc::Build::new().cpp(true).std("c++17").file("src/windows_apps.cpp").compile("opendive_apps");
            cc::Build::new().cpp(true).std("c++17").flag_if_supported("/EHsc").file("src/windows_aec.cpp").compile("opendive_aec");
            for lib in ["ole32","oleaut32","oleacc","uuid","user32","gdi32","shell32","propsys"]{println!("cargo:rustc-link-lib={lib}");}
            if std::env::var_os("CARGO_FEATURE_VISUAL_OCR").is_some(){
                println!("cargo:rerun-if-env-changed=WindowsSdkDir");
                println!("cargo:rerun-if-env-changed=WindowsSDKVersion");
                let include=winrt_include();
                println!("cargo:warning=visual-ocr WinRT headers: {}",include.display());
                cc::Build::new().cpp(true).std("c++20").flag_if_supported("/EHsc").include(include).file("src/windows_visual.cpp").compile("opendive_visual");
                for lib in ["d3d11","dxgi","dwmapi","windowsapp"]{println!("cargo:rustc-link-lib={lib}");}
            }
        }
    }
}

#[cfg(windows)]
fn winrt_include()->std::path::PathBuf{
    use std::{env,path::{Path,PathBuf}};
    fn usable(p:&Path)->bool{p.join("winrt/Windows.Graphics.Capture.h").is_file()&&p.join("winrt/Windows.Media.Ocr.h").is_file()}
    // Honor the explicitly selected SDK first. Otherwise use the same
    // MSVC tool environment cc discovers through Visual Studio.
    if let (Some(root),Ok(version))=(env::var_os("WindowsSdkDir"),env::var("WindowsSDKVersion")){
        let p=PathBuf::from(root).join("Include").join(version.trim_end_matches(['\\','/'])).join("cppwinrt");
        assert!(usable(&p),"selected Windows SDK lacks C++ WinRT capture/OCR headers");
        return p;
    }
    let tool=cc::Build::new().cpp(true).get_compiler();
    let mut lists=Vec::new();
    if let Some(v)=env::var_os("INCLUDE"){lists.push(v);}
    for(k,v)in tool.env(){if k.to_string_lossy().eq_ignore_ascii_case("INCLUDE"){lists.push(v.clone());}}
    for list in lists{
        for p in env::split_paths(&list){
            if usable(&p){return p;}
            if let Some(parent)=p.parent(){
                let candidate=parent.join("cppwinrt");
                if usable(&candidate){return candidate;}
            }
        }
    }
    // Do not silently mix SDK versions. A machine without a discoverable
    // compatible SDK must install/select one before building this feature.
    panic!("visual-ocr requires a Windows SDK with C++ WinRT headers; select the SDK in the MSVC developer environment");
}
