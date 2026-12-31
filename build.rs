use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_tool(name: &str, env_var: &str, fallback: &str) -> Option<PathBuf> {
    if let Ok(value) = env::var(env_var) {
        let path = PathBuf::from(value);
        if path.exists() {
            return Some(path);
        }
    }
    let fallback = PathBuf::from(fallback);
    if fallback.exists() {
        return Some(fallback);
    }
    which(name)
}

fn which(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    for dir in env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.exists() {
            return Some(candidate);
        }
        if !name.ends_with(".exe") {
            let candidate = dir.join(format!("{name}.exe"));
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

fn emit_prefill_defaults() {
    println!("cargo:rerun-if-env-changed=BUTTNO_PUBLIC_BUILD");
    println!("cargo:rerun-if-changed=.local/prefill.json");
    if env::var("BUTTNO_PUBLIC_BUILD").as_deref() == Ok("1") {
        return;
    }
    let Ok(text) = fs::read_to_string(".local/prefill.json") else {
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    for (key, env_name) in [
        ("name", "BUTTNO_PREFILL_NAME"),
        ("address", "BUTTNO_PREFILL_HOST"),
        ("username", "BUTTNO_PREFILL_USER"),
        ("password", "BUTTNO_PREFILL_PASS"),
        ("mountpoint", "BUTTNO_PREFILL_MOUNTPOINT"),
    ] {
        if let Some(text) = value.get(key).and_then(|item| item.as_str()) {
            let clean = text.replace(['\r', '\n'], " ");
            println!("cargo:rustc-env={env_name}={clean}");
        }
    }
    if let Some(port) = value.get("port").and_then(|item| item.as_u64()) {
        println!("cargo:rustc-env=BUTTNO_PREFILL_PORT={port}");
    }
}

fn strip_verbatim_prefix(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

fn main() {
    emit_prefill_defaults();
    println!("cargo:rerun-if-changed=assets/BUTTno.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let cargo_version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.3.3-a".into());
    let version =
        env::var("BUTTNO_DISPLAY_VERSION").unwrap_or_else(|_| cargo_version.replace('-', ""));
    let version_parts: Vec<u16> = version
        .split('.')
        .take(4)
        .map(|part| {
            part.chars()
                .take_while(|character| character.is_ascii_digit())
                .collect::<String>()
                .parse::<u16>()
                .unwrap_or(0)
        })
        .collect();
    let file_version = format!(
        "{},{},{},{}",
        version_parts.first().copied().unwrap_or(0),
        version_parts.get(1).copied().unwrap_or(0),
        version_parts.get(2).copied().unwrap_or(0),
        version_parts.get(3).copied().unwrap_or(0)
    );
    let manifest_path = out_dir.join("buttno.manifest");
    fs::write(
        &manifest_path,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="amd64" name="BUTTno" type="win32"/>
  <description>BUTTno broadcast studio</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="amd64" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>
"#,
    )
    .expect("write manifest");

    let icon_path = Path::new("assets/BUTTno.ico")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("assets/BUTTno.ico"));
    let manifest_string = strip_verbatim_prefix(&manifest_path).replace('\\', "\\\\");
    let icon_string = strip_verbatim_prefix(&icon_path).replace('\\', "\\\\");
    let rc_path = out_dir.join("buttno.rc");
    fs::write(
        &rc_path,
        format!(
            r#"1 ICON "{icon_string}"
1 24 "{manifest_string}"
1 VERSIONINFO
FILEVERSION {file_version}
PRODUCTVERSION {file_version}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "BUTTno"
      VALUE "FileDescription", "BUTTno broadcast studio"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "buttno"
      VALUE "OriginalFilename", "buttno.exe"
      VALUE "ProductName", "BUTTno"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
        ),
    )
    .expect("write resource script");

    let rc_tool = find_tool("llvm-rc", "LLVM_RC", "/opt/homebrew/opt/llvm/bin/llvm-rc")
        .expect("llvm-rc not found; install LLVM or set LLVM_RC");
    let cvtres_tool = find_tool(
        "llvm-cvtres",
        "LLVM_CVTRES",
        "/opt/homebrew/opt/llvm/bin/llvm-cvtres",
    )
    .or_else(|| find_tool("cvtres", "CVTRES", "cvtres"))
    .expect("llvm-cvtres or cvtres not found; install LLVM or set LLVM_CVTRES/CVTRES");
    let obj_path = out_dir.join("buttno_resources.obj");
    let status = Command::new(&rc_tool)
        .current_dir(&out_dir)
        .arg("/nologo")
        .arg("/fo")
        .arg("buttno.res")
        .arg("buttno.rc")
        .status()
        .expect("run llvm-rc");
    if !status.success() {
        panic!("llvm-rc failed with {status}");
    }
    let status = Command::new(&cvtres_tool)
        .current_dir(&out_dir)
        .arg("/nologo")
        .arg("/machine:x64")
        .arg("/out:buttno_resources.obj")
        .arg("buttno.res")
        .status()
        .expect("run llvm-cvtres");
    if !status.success() {
        panic!("llvm-cvtres failed with {status}");
    }
    println!("cargo:rustc-link-arg={}", obj_path.display());
}
