//! Compatibility for operations which still return a display-ready String.
//! New operations should pass a raw cause to `with_detail` or `with_cause`.
use crate::i18n;

// Explorer's legacy API returns a localized reason followed by machine
// fields. Only convert a known reason at the beginning of an error. The
// variable portion (paths, identifiers and the property dump) is opaque.
const NATIVE_REASONS: &[(&str, &str)] = &[
    ("桌面连接准备失败 (Component)", "Failed to prepare the desktop connection (Component)"),
    ("无法获取应用程序目录", "Could not locate the application directory"),
    ("无法读取 MSIX 标记", "Could not read the MSIX marker"),
    ("msix 必须是普通文件", "MSIX marker must be a regular file"),
    ("无法读取包内桌面组件", "Could not read the packaged desktop component"),
    ("无法查询 MSIX 包身份", "Could not query the MSIX package identity"),
    ("无法获取 MSIX LocalState", "Could not locate MSIX LocalState"),
    ("桌面组件过大", "Desktop component is too large"),
    ("计算桌面组件 SHA256 失败", "Desktop component SHA256 calculation failed"),
    ("桌面组件缓存路径类型异常或包含重解析点", "Invalid desktop component cache path or reparse point"),
    ("桌面组件缓存内容不匹配", "Desktop component cache mismatch"),
    ("桌面组件部署正在进行或无法锁定", "Desktop component deployment is in progress or the lock is unavailable"),
    ("无法部署 MSIX 桌面组件", "Failed to deploy the MSIX desktop component"),
    ("无法确定 Explorer 进程", "Could not identify the Explorer process"),
    ("无法确认 Explorer 桌面组件已释放", "Could not verify that Explorer released the desktop component"),
    ("桌面窗口已失效", "The desktop window is no longer valid"),
    ("握手期间桌面或控制窗口已失效，将重新定位", "Desktop or controller window lost during handshake"),
    ("握手期间桌面视图已被替换，将重新定位", "Desktop view replaced during handshake"),
    ("桌面过滤连接失败", "Desktop filter connection failed"),
    ("桌面握手被退出请求中断", "Shutdown interrupted the desktop handshake"),
    ("Explorer 在 3 秒内未确认桌面过滤连接", "Explorer did not acknowledge the desktop filter connection within 3 seconds"),
    ("桌面或控制窗口无效", "Invalid desktop or controller window"),
    ("Explorer 中的旧桌面组件尚未释放。请稍后重试；若持续出现，请重启资源管理器后再启动 LucidDesk。", "Explorer has not released the previous LucidDesk desktop component"),
    ("桌面窗口已变化，正在重试", "Desktop window changed, retrying"),
    ("桌面组件路径解析失败", "Failed to resolve the desktop component path"),
    ("桌面过滤连接已超时，等待重新连接", "Desktop filter connection timed out, waiting to reconnect"),
    ("桌面分组同步尚未完成", "Desktop group synchronization is pending"),
    ("桌面过滤连接已断开", "Desktop filter disconnected"),
    ("桌面分组同步确认超时", "Desktop group synchronization acknowledgement timed out"),
    ("桌面过滤请求未完成", "Desktop filter request incomplete"),
    ("桌面分组同步尚未完成，请稍后重试", "Desktop group synchronization is pending, retry later"),
    ("已有活动身份更新", "Identity update already active"),
    ("桌面过滤请求正在执行，不能重入提交", "Desktop filter request in progress, reentrant submission rejected"),
    ("桌面过滤请求发送失败，执行结果不确定", "Failed to send the desktop filter request, outcome unknown"),
    ("Explorer 拒绝桌面过滤请求", "Explorer rejected the desktop filter request"),
    ("桌面显隐请求失败", "Desktop visibility request failed"),
    ("桌面项目更新失败", "Desktop item update failed"),
    ("桌面过滤失败，已请求恢复原生项目", "Desktop filter failed, requested native item restoration"),
    ("桌面项目更新被退出请求中断", "Shutdown interrupted the desktop item update"),
    ("等待确认期间桌面过滤连接已断开", "Desktop filter disconnected while waiting for acknowledgement"),
    ("桌面项目更新响应超时", "Desktop item update response timed out"),
    ("桌面过滤响应超时", "Desktop filter response timed out"),
    ("桌面项目数量连续不一致", "Persistent desktop item count mismatch"),
    ("桌面过滤清单在读取期间变化，暂不写入", "Desktop filter inventory changed while being read, write deferred"),
    ("桌面过滤请求无效", "Invalid desktop filter request"),
    ("桌面项目位置无效", "Invalid desktop item position"),
    ("桌面项目标识无效", "Invalid desktop item identity"),
    ("桌面项目标识过长", "Desktop item identity is too long"),
    ("桌面过滤请求过大", "Desktop filter request is too large"),
];

// Older storage failures use an English envelope with a localized cause.
// Keep version numbers, schema object names and any outer error context.
fn workspace_error(message: &str) -> Option<String> {
    let (context, cause) = message.split_once("invalid workspace data: ")?;
    if !context.is_empty() && !context.ends_with('\n') && !context.ends_with(": ") {
        return None;
    }
    let reason = match cause {
        "config.toml 已被外部修改，请先重新加载配置后再保存。" => "config.toml changed on disk, reload before saving".into(),
        "备份数据库缺少工作区表。" => "backup database is missing workspace tables".into(),
        _ => {
            if let Some(version) = cause.strip_prefix("数据库版本不兼容（")
                .and_then(|s| s.strip_suffix("），请使用支持该版本的 LucidDesk。")) {
                format!("unsupported database version {version}")
            } else {
                let name = cause.strip_prefix("数据库结构不兼容（")?.strip_suffix("），请使用新的开发数据目录。")?;
                format!("incompatible database schema for {name}")
            }
        }
    };
    Some(format!("{context}invalid workspace data: {reason}"))
}

pub(crate) fn diagnostic(message: &str) -> String {
    if message.trim().is_empty() {
        return i18n::english("error-unknown", &[]);
    }
    // A desktop operation can fail before the first probe, or while
    // queuing a warning. Treat the localized heading and cause separately.
    if let Some((head, cause)) = message.split_once('\n') {
        let header = i18n::english("desktop-groups-unavailable", &[]);
        if head == header || i18n::english_error(head).as_deref() == Some(&header) {
            return format!("{header}\n{}", diagnostic_cause(cause));
        }
    }
    diagnostic_cause(message)
}

fn native_boundary(suffix: &str) -> bool {
    suffix.is_empty() || suffix.starts_with(" (") || suffix.starts_with("; ") || suffix.starts_with(": ")
}

pub(crate) fn native_reason_match(message: &str) -> Option<(&'static str, &str)> {
    NATIVE_REASONS.iter().find_map(|(display, reason)| {
        let suffix = message.strip_prefix(display)?;
        native_boundary(suffix).then_some((*reason, suffix))
    })
}

fn diagnostic_cause(message: &str) -> String {
    if let Some(english) = i18n::english_error(message) {
        return workspace_error(&english).unwrap_or(english);
    }
    if message.is_ascii() { return message.to_owned(); }
    if let Some(text) = workspace_error(message) { return text; }
    let mut remaining = message;
    let mut translated = String::new();
    while let Some((reason, suffix)) = NATIVE_REASONS.iter().find_map(|(display, reason)| {
        let suffix = remaining.strip_prefix(display)?;
        native_boundary(suffix).then_some((reason, suffix))
    }) {
        translated.push_str(reason);
        if let Some(cause) = suffix.strip_prefix(": ") {
            translated.push_str(": ");
            remaining = cause;
        } else {
            remaining = suffix;
            break;
        }
    }
    translated.push_str(remaining);
    translated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_text_is_independent_of_the_selected_ui_language() {
        for locale in 0..7 {
            i18n::with_locale(locale, || {
                let key = "ui-explorer-disconnected-waiting-to-reconnect";
                let localized = i18n::text(key);
                let english = i18n::english(key, &[]);
                let details = super::super::record("test.locale", localized);
                assert!(details.contains(&english), "{locale}: {details}");
                assert_eq!(i18n::text(key), localized);
                assert_eq!(diagnostic("  "), i18n::english("error-unknown", &[]));
                for (key, arg) in [
                    ("ui-could-not-load-app-icon", "error"),
                    ("ui-could-not-save-group", "error"),
                    ("update-recovery-required", "folder"),
                    ("ui-could-not-open-powertoys-peek", "error"),
                    ("ui-cannot-read-folder-check-the-path-and-permissions-n", "error"),
                ] {
                    let args = [(arg, r"D:\文档\日本語\桌面过滤连接失败.dll".into())];
                    let localized = i18n::format(key, &args);
                    assert_eq!(diagnostic(&localized), i18n::english(key, &args), "{key} {locale}");
                }
            });
        }
    }

    #[test]
    fn storage_causes_keep_the_version_and_affected_table_in_english() {
        for (cause, expected) in [
            ("数据库版本不兼容（999），请使用支持该版本的 LucidDesk。", "unsupported database version 999"),
            ("数据库结构不兼容（panels），请使用新的开发数据目录。", "incompatible database schema for panels"),
            ("备份数据库缺少工作区表。", "missing workspace tables"),
            ("config.toml 已被外部修改，请先重新加载配置后再保存。", "config.toml changed on disk"),
        ] {
            let error = luciddesk_storage::StoreError::InvalidData(cause.into()).to_string();
            assert!(diagnostic(&error).contains(expected));
            for locale in 0..7 {
                i18n::with_locale(locale, || {
                    let visible = i18n::format("ui-could-not-save-group", &[("error", error.clone())]);
                    let detail = diagnostic(&visible);
                    assert!(detail.contains(expected) && !detail.contains(cause), "{detail}");
                });
            }
        }
    }

    #[test]
    fn windows_errors_keep_the_hresult_without_the_system_language() {
        for code in [0x8007_0005_u32, 0x8007_0002, 0x8000_4005] {
            let error = windows::core::Error::from_hresult(windows::core::HRESULT(code.cast_signed()));
            let diagnostic = luciddesk_diagnostics::error_chain(&error);
            assert!(diagnostic.is_ascii(), "0x{code:08X}: {diagnostic}");
            assert!(diagnostic.to_ascii_uppercase().contains(&format!("{code:08X}")), "{diagnostic}");
        }
    }

    #[test]
    fn desktop_reasons_preserve_codes_paths_and_native_context() {
        for (display, reason) in NATIVE_REASONS {
            assert_eq!(diagnostic(display), *reason);
            assert!(reason.is_ascii());
        }
        assert_eq!(diagnostic("桌面过滤连接失败 (0x80070005); object_count=8; stage=4"),
            "Desktop filter connection failed (0x80070005); object_count=8; stage=4");
        assert_eq!(diagnostic("桌面连接准备失败 (Component): 无法部署 MSIX 桌面组件: 桌面组件缓存内容不匹配"),
            "Failed to prepare the desktop connection (Component): Failed to deploy the MSIX desktop component: Desktop component cache mismatch");
        let path = r"D:\桌面过滤连接失败\我的文档.txt";
        assert_eq!(diagnostic(path), path);
        assert_eq!(diagnostic("桌面过滤连接失败.txt"), "桌面过滤连接失败.txt");
    }
}
