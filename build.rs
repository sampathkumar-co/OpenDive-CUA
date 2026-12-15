fn main(){
    println!("cargo:rerun-if-changed=src/windows_uia.cpp");
    #[cfg(windows)] {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref()==Ok("windows"){
            cc::Build::new().cpp(true).std("c++17").file("src/windows_uia.cpp").compile("opendive_uia");
            for lib in ["ole32","oleaut32","uiautomationcore","uuid","user32"]{println!("cargo:rustc-link-lib={lib}");}
        }
    }
}
