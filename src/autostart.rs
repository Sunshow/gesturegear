use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutostartState {
    #[default]
    Disabled,
    Enabled,
    /// macOS 13+ SMAppServiceStatusRequiresApproval：
    /// 用户曾在「系统设置 → 通用 → 登录项与扩展」中关闭该项，需在系统设置中重新允许。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    RequiresApproval,
}

impl AutostartState {
    pub fn is_enabled(self) -> bool {
        self == Self::Enabled
    }
}

#[cfg(any(target_os = "macos", test))]
const MACOS_BUNDLE_ID: &str = "com.sunshow.gesturegear";
#[cfg(any(target_os = "macos", test))]
const MACOS_PLIST_NAME: &str = "com.sunshow.gesturegear.plist";

#[cfg(any(not(target_os = "macos"), test))]
const XDG_DESKTOP_NAME: &str = "gesturegear.desktop";

pub fn query_state() -> AutostartState {
    #[cfg(target_os = "macos")]
    {
        let sm_status = unsafe { crate::macos::gg_macos_smapp_autostart_status() };
        if sm_status == 1 {
            return AutostartState::Enabled;
        }
        if let Some(agents_dir) = default_macos_launch_agents_dir() {
            if query_state_in_macos_agents_dir(&agents_dir).is_enabled() {
                return AutostartState::Enabled;
            }
        }
        if sm_status == 2 {
            return AutostartState::RequiresApproval;
        }
        AutostartState::Disabled
    }

    #[cfg(not(target_os = "macos"))]
    {
        match default_xdg_autostart_dir() {
            Some(dir) => query_state_in_xdg_dir(&dir),
            None => AutostartState::Disabled,
        }
    }
}

pub fn set_enabled(enabled: bool) -> Result<AutostartState, String> {
    #[cfg(target_os = "macos")]
    {
        if enabled {
            let sm_res = unsafe { crate::macos::gg_macos_smapp_set_autostart(true) };
            match sm_res {
                1 => {
                    // 原生 SMAppService 已接管登录项，顺带清理旧版/回退 LaunchAgents plist 防止重复注册
                    if let Some(agents_dir) = default_macos_launch_agents_dir() {
                        let _ = remove_file_if_exists(&agents_dir.join(MACOS_PLIST_NAME));
                    }
                    Ok(AutostartState::Enabled)
                }
                2 => Ok(AutostartState::RequiresApproval),
                _ => {
                    let agents_dir = default_macos_launch_agents_dir()
                        .ok_or_else(|| "无法解析 HOME 目录以写入 ~/Library/LaunchAgents".to_string())?;
                    let exe = resolve_current_exe_path()?;
                    set_enabled_in_macos_agents_dir(&agents_dir, &exe, true)
                }
            }
        } else {
            let _ = unsafe { crate::macos::gg_macos_smapp_set_autostart(false) };
            if let Some(agents_dir) = default_macos_launch_agents_dir() {
                let _ = set_enabled_in_macos_agents_dir(&agents_dir, Path::new(""), false);
            }
            Ok(query_state())
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let dir = default_xdg_autostart_dir()
            .ok_or_else(|| "无法解析 XDG_CONFIG_HOME 或 HOME 目录".to_string())?;
        if enabled {
            let exe = resolve_current_exe_path()?;
            set_enabled_in_xdg_dir(&dir, &exe, true)
        } else {
            set_enabled_in_xdg_dir(&dir, Path::new(""), false)
        }
    }
}

fn resolve_current_exe_path() -> Result<PathBuf, String> {
    env::current_exe().map_err(|e| format!("无法获取当前可执行文件路径: {e}"))
}

fn remove_file_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("移除自启配置文件失败 ({}): {e}", path.display())),
    }
}

#[cfg(target_os = "macos")]
fn default_macos_launch_agents_dir() -> Option<PathBuf> {
    let home = env::var_os("HOME").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(home).join("Library").join("LaunchAgents"))
}

#[cfg(any(target_os = "macos", test))]
fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(any(target_os = "macos", test))]
pub fn build_macos_launch_agent_plist(exe_path: &Path) -> String {
    let escaped_exe = xml_escape(&exe_path.to_string_lossy());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
\t<key>Label</key>\n\
\t<string>{label}</string>\n\
\t<key>AssociatedBundleIdentifiers</key>\n\
\t<array>\n\
\t\t<string>{label}</string>\n\
\t</array>\n\
\t<key>ProgramArguments</key>\n\
\t<array>\n\
\t\t<string>{exe}</string>\n\
\t</array>\n\
\t<key>RunAtLoad</key>\n\
\t<true/>\n\
\t<key>KeepAlive</key>\n\
\t<false/>\n\
\t<key>ProcessType</key>\n\
\t<string>Interactive</string>\n\
</dict>\n\
</plist>\n",
        label = MACOS_BUNDLE_ID,
        exe = escaped_exe
    )
}

#[cfg(any(target_os = "macos", test))]
fn plist_key_bool(xml: &str, key_name: &str) -> Option<bool> {
    let needle = format!("<key>{key_name}</key>");
    let pos = xml.find(&needle)?;
    let rest = xml[pos + needle.len()..].trim_start();
    if rest.starts_with("<true/>") || rest.starts_with("<true />") {
        Some(true)
    } else if rest.starts_with("<false/>") || rest.starts_with("<false />") {
        Some(false)
    } else {
        None
    }
}

#[cfg(any(target_os = "macos", test))]
pub fn plist_has_run_at_load(xml: &str) -> bool {
    if plist_key_bool(xml, "Disabled") == Some(true) {
        return false;
    }
    plist_key_bool(xml, "RunAtLoad") == Some(true)
}

#[cfg(any(target_os = "macos", test))]
pub fn query_state_in_macos_agents_dir(agents_dir: &Path) -> AutostartState {
    let plist_path = agents_dir.join(MACOS_PLIST_NAME);
    let Ok(contents) = fs::read_to_string(&plist_path) else {
        return AutostartState::Disabled;
    };
    if plist_has_run_at_load(&contents) {
        AutostartState::Enabled
    } else {
        AutostartState::Disabled
    }
}

#[cfg(any(target_os = "macos", test))]
pub fn set_enabled_in_macos_agents_dir(
    agents_dir: &Path,
    exe_path: &Path,
    enabled: bool,
) -> Result<AutostartState, String> {
    let plist_path = agents_dir.join(MACOS_PLIST_NAME);
    if enabled {
        fs::create_dir_all(agents_dir)
            .map_err(|e| format!("创建 LaunchAgents 目录失败 ({}): {e}", agents_dir.display()))?;
        let xml = build_macos_launch_agent_plist(exe_path);
        fs::write(&plist_path, xml)
            .map_err(|e| format!("写入 LaunchAgent 配置失败 ({}): {e}", plist_path.display()))?;
        Ok(AutostartState::Enabled)
    } else {
        remove_file_if_exists(&plist_path)?;
        Ok(AutostartState::Disabled)
    }
}

#[cfg(not(target_os = "macos"))]
fn default_xdg_autostart_dir() -> Option<PathBuf> {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("autostart"));
    }
    let home = env::var_os("HOME").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(home).join(".config").join("autostart"))
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn quote_xdg_exec_arg(raw: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(',
        ')', '`',
    ];
    if !raw.chars().any(|c| RESERVED.contains(&c)) {
        return raw.to_string();
    }
    let mut quoted = String::with_capacity(raw.len() + 4);
    quoted.push('"');
    for ch in raw.chars() {
        if matches!(ch, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    quoted
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn build_xdg_desktop_entry(exe_path: &Path) -> String {
    let exec = quote_xdg_exec_arg(&exe_path.to_string_lossy());
    format!(
        "[Desktop Entry]\n\
Type=Application\n\
Name=GestureGear\n\
Comment=Context-aware smart floating orb, virtual trackpad, keyboard, and AI Agent pad\n\
Exec={exec}\n\
Terminal=false\n\
Categories=Utility;Accessibility;\n\
StartupNotify=false\n\
X-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn desktop_entry_is_enabled(contents: &str) -> bool {
    let mut in_desktop_entry = false;
    let mut has_exec = false;
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("Hidden") && val.eq_ignore_ascii_case("true") {
            return false;
        }
        if key.eq_ignore_ascii_case("X-GNOME-Autostart-enabled")
            && val.eq_ignore_ascii_case("false")
        {
            return false;
        }
        if key == "Exec" && !val.is_empty() {
            has_exec = true;
        }
    }
    has_exec
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn query_state_in_xdg_dir(autostart_dir: &Path) -> AutostartState {
    let desktop_path = autostart_dir.join(XDG_DESKTOP_NAME);
    let Ok(contents) = fs::read_to_string(&desktop_path) else {
        return AutostartState::Disabled;
    };
    if desktop_entry_is_enabled(&contents) {
        AutostartState::Enabled
    } else {
        AutostartState::Disabled
    }
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn set_enabled_in_xdg_dir(
    autostart_dir: &Path,
    exe_path: &Path,
    enabled: bool,
) -> Result<AutostartState, String> {
    let desktop_path = autostart_dir.join(XDG_DESKTOP_NAME);
    if enabled {
        fs::create_dir_all(autostart_dir)
            .map_err(|e| format!("创建 XDG autostart 目录失败 ({}): {e}", autostart_dir.display()))?;
        let entry = build_xdg_desktop_entry(exe_path);
        fs::write(&desktop_path, entry)
            .map_err(|e| format!("写入自启桌面项失败 ({}): {e}", desktop_path.display()))?;
        Ok(AutostartState::Enabled)
    } else {
        remove_file_if_exists(&desktop_path)?;
        Ok(AutostartState::Disabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_test_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = env::temp_dir().join(format!(
            "gesturegear-autostart-test-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn macos_launch_agent_plist_roundtrip_and_xml_escaping() {
        let dir = make_temp_test_dir("macos");
        assert_eq!(query_state_in_macos_agents_dir(&dir), AutostartState::Disabled);

        let tricky_exe = Path::new("/Users/test/Apps & Tools/GestureGear.app/Contents/MacOS/gesturegear");
        let st = set_enabled_in_macos_agents_dir(&dir, tricky_exe, true).expect("enable plist");
        assert_eq!(st, AutostartState::Enabled);
        assert_eq!(query_state_in_macos_agents_dir(&dir), AutostartState::Enabled);

        let plist_path = dir.join(MACOS_PLIST_NAME);
        let xml = fs::read_to_string(&plist_path).expect("read plist");
        assert!(xml.contains("Apps &amp; Tools/GestureGear.app/Contents/MacOS/gesturegear"));
        assert!(xml.contains("<key>AssociatedBundleIdentifiers</key>"));
        assert!(plist_has_run_at_load(&xml));

        // 显式 Disabled=true 或 RunAtLoad=false 时应判定为未启用
        let disabled_xml = xml.replace("<key>RunAtLoad</key>\n\t<true/>", "<key>Disabled</key>\n\t<true/>\n\t<key>RunAtLoad</key>\n\t<true/>");
        assert!(!plist_has_run_at_load(&disabled_xml));
        let false_xml = xml.replace("<key>RunAtLoad</key>\n\t<true/>", "<key>RunAtLoad</key>\n\t<false/>");
        assert!(!plist_has_run_at_load(&false_xml));

        let off = set_enabled_in_macos_agents_dir(&dir, tricky_exe, false).expect("disable plist");
        assert_eq!(off, AutostartState::Disabled);
        assert!(!plist_path.exists());
        assert_eq!(query_state_in_macos_agents_dir(&dir), AutostartState::Disabled);
        // 幂等重复关闭不报错
        assert_eq!(
            set_enabled_in_macos_agents_dir(&dir, tricky_exe, false).expect("idempotent disable"),
            AutostartState::Disabled
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn linux_xdg_desktop_entry_roundtrip_and_exec_quoting() {
        let dir = make_temp_test_dir("xdg");
        assert_eq!(query_state_in_xdg_dir(&dir), AutostartState::Disabled);

        let plain_exe = Path::new("/home/user/.local/bin/gesturegear");
        assert_eq!(
            quote_xdg_exec_arg(&plain_exe.to_string_lossy()),
            "/home/user/.local/bin/gesturegear"
        );

        let spaced_exe = Path::new("/home/user/My Apps/gesture$gear");
        assert_eq!(
            quote_xdg_exec_arg(&spaced_exe.to_string_lossy()),
            "\"/home/user/My Apps/gesture\\$gear\""
        );

        let st = set_enabled_in_xdg_dir(&dir, spaced_exe, true).expect("enable xdg autostart");
        assert_eq!(st, AutostartState::Enabled);
        assert_eq!(query_state_in_xdg_dir(&dir), AutostartState::Enabled);

        let desktop_path = dir.join(XDG_DESKTOP_NAME);
        let entry = fs::read_to_string(&desktop_path).expect("read desktop file");
        assert!(entry.contains("Exec=\"/home/user/My Apps/gesture\\$gear\""));
        assert!(desktop_entry_is_enabled(&entry));

        // X-GNOME-Autostart-enabled=false 或 Hidden=true 应识别为未开启
        let gnome_off = entry.replace(
            "X-GNOME-Autostart-enabled=true",
            "X-GNOME-Autostart-enabled=false",
        );
        assert!(!desktop_entry_is_enabled(&gnome_off));
        let hidden_on = format!("{entry}Hidden=true\n");
        assert!(!desktop_entry_is_enabled(&hidden_on));

        let off = set_enabled_in_xdg_dir(&dir, spaced_exe, false).expect("disable xdg autostart");
        assert_eq!(off, AutostartState::Disabled);
        assert!(!desktop_path.exists());
        assert_eq!(query_state_in_xdg_dir(&dir), AutostartState::Disabled);

        let _ = fs::remove_dir_all(&dir);
    }
}
