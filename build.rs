// --- Recursos nativos de Windows ---

#[cfg(target_os = "windows")]
const DPI_MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="0.1.5.0" processorArchitecture="*" name="NavIto.Browser" type="win32"/>
  <description>NavIto</description>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#;

fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set_manifest(DPI_MANIFEST);
        res.set("ProductName", "NavIto");
        res.set("CompanyName", "NelHsito");
        res.set("FileDescription", "NavIto");
        res.set("LegalCopyright", "Copyright © 2026 NelHsito");
        if let Err(err) = res.compile() {
            eprintln!("Failed to compile Windows resources: {err}");
            std::process::exit(1);
        }
    }
}
