//! 应用更新检查的偏好。
//!
//! 这一节只描述读者要不要在启动时检查、多久检查一次，以及哪几版已经忽略。
//! 检查结果状态住在 folio-app 的服务实体里；这里只存能跨进程保留的偏好与时间戳。
//! 字段走 `serde(default)`，老配置文件缺整节时也读得出来。

use serde::{Deserialize, Serialize};

/// 启动时自动检查的频率。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateFrequency {
    /// 每次启动都检查，但受 [`Update::MIN_INTERVAL_SECS`] 硬下限约束。
    #[default]
    Always,
    /// 距上次成功检查至少一天。
    Daily,
    /// 距上次成功检查至少一周。
    Weekly,
}

impl UpdateFrequency {
    /// 设置界面与配置文件共用的值，按界面顺序。
    pub const ALL: &'static [Self] = &[Self::Always, Self::Daily, Self::Weekly];

    /// 配置文件与设置界面用的键名。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
        }
    }

    /// 认不出的值回落 `Always`：手改坏一个键不该让整节 `Update` 退回默认丢失其它偏好。
    pub fn parse(value: &str) -> Self {
        match value {
            "daily" => Self::Daily,
            "weekly" => Self::Weekly,
            _ => Self::Always,
        }
    }

    /// 两次自动检查之间至少隔多少秒。
    pub fn interval_secs(self) -> i64 {
        match self {
            Self::Always => Update::MIN_INTERVAL_SECS,
            Self::Daily => 24 * 60 * 60,
            Self::Weekly => 7 * 24 * 60 * 60,
        }
    }
}

/// 自动检查偏好。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Update {
    /// 启动时自动检查新版本。关掉后客户端不发任何更新请求。
    pub enabled: bool,
    /// 自动检查频率。
    pub frequency: UpdateFrequency,
    /// 已忽略的版本（不带 `v` 前缀），自动检查到这些版时不再提醒。
    pub ignored_versions: Vec<String>,
    /// 上一次成功检查的 Unix 秒；未来值或在下限内的值由 [`normalized`](Self::normalized) 规整。
    pub last_check: Option<i64>,
}

impl Update {
    /// 即使每次启动都查，也要留出五分钟硬下限：反复崩溃重启不该把 GitHub 匿名配额打光。
    pub const MIN_INTERVAL_SECS: i64 = 5 * 60;

    /// 规整忽略表与时间戳：去空、去重、丢掉未来时间。
    pub fn normalized(mut self) -> Self {
        let mut seen = std::collections::BTreeSet::new();
        self.ignored_versions = self
            .ignored_versions
            .into_iter()
            .map(|version| version.trim().trim_start_matches('v').to_owned())
            .filter(|version| !version.is_empty() && seen.insert(version.clone()))
            .collect();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0);
        if self.last_check.is_some_and(|at| at > now || at < 0) {
            self.last_check = None;
        }
        self
    }
}

impl Default for Update {
    fn default() -> Self {
        Self {
            enabled: true,
            frequency: UpdateFrequency::Always,
            ignored_versions: Vec::new(),
            last_check: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Update, UpdateFrequency};

    #[test]
    fn a_missing_section_is_enabled() {
        let update: Update = serde_json::from_str("{}").unwrap();
        assert!(update.enabled);
        assert_eq!(update.frequency, UpdateFrequency::Always);
        assert!(update.ignored_versions.is_empty());
        assert_eq!(update.last_check, None);
    }

    #[test]
    fn ignored_versions_are_normalized() {
        let update = Update {
            ignored_versions: vec!["  v0.1.5 ".into(), "0.1.5".into(), "".into()],
            last_check: Some(i64::MAX),
            ..Update::default()
        }
        .normalized();
        assert_eq!(update.ignored_versions, vec!["0.1.5"]);
        assert_eq!(update.last_check, None);
    }

    #[test]
    fn unknown_frequency_falls_back() {
        let update = Update {
            frequency: UpdateFrequency::parse("hourly"),
            ..Update::default()
        };
        assert_eq!(update.frequency, UpdateFrequency::Always);
    }
}
