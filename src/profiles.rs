//! Select an installed XXL app independently of its local, user-assigned role.

use crate::adb::{Adb, Device, Transport};
pub use crate::login::{OFFLINE_PACKAGE, PACKAGE};
use crate::ports::Instance;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const OFFPLUS_PACKAGE: &str = "com.nightfun.xxl.offplus";
/// 国际服（Google Play）包名；尚未在真机验证。
pub const GLOBAL_PACKAGE: &str = "com.megagames.xxlwoofia";
const SUPPORTED: [&str; 4] = [PACKAGE, OFFLINE_PACKAGE, OFFPLUS_PACKAGE, GLOBAL_PACKAGE];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    Large,
    Small,
}

impl AccountKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Large => "大号",
            Self::Small => "小号",
        }
    }
}

pub type DeviceProfiles = BTreeMap<String, AccountKind>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GameApp {
    pub user: u32,
    pub package: &'static str,
}

impl GameApp {
    pub fn label(self) -> &'static str {
        match self.package {
            PACKAGE => "官服",
            OFFLINE_PACKAGE => "离线版",
            OFFPLUS_PACKAGE => "offplus",
            GLOBAL_PACKAGE => "国际服",
            _ => "未知应用",
        }
    }

    pub fn profile_key(self, instance: Option<&Instance>, serial: &str) -> String {
        let player = player_key(instance, serial);
        format!("{player}/u{}/{}", self.user, self.package)
    }
}

fn player_key(instance: Option<&Instance>, serial: &str) -> String {
    match instance {
        Some(i) => match i.created {
            Some(stamp) => format!("mumu/{}/{stamp}", i.index),
            None => format!("mumu/{}/adb/{serial}", i.index),
        },
        None => format!("adb/{serial}"),
    }
}

/// Summary of saved labels for a player, never a choice of user or app.
pub fn saved_roles(
    profiles: &DeviceProfiles,
    instance: Option<&Instance>,
    serial: &str,
) -> &'static str {
    let prefix = format!("{}/u", player_key(instance, serial));
    let mut large = false;
    let mut small = false;
    for (key, role) in profiles {
        if key.starts_with(&prefix) {
            match role {
                AccountKind::Large => large = true,
                AccountKind::Small => small = true,
            }
        }
    }
    match (large, small) {
        (true, true) => " · 大号 / 小号",
        (true, false) => " · 大号",
        (false, true) => " · 小号",
        _ => "",
    }
}

fn installed(user: u32, output: &str) -> Vec<GameApp> {
    SUPPORTED
        .into_iter()
        .filter(|&package| {
            output
                .lines()
                .any(|line| line.trim().strip_prefix("package:") == Some(package))
        })
        .map(|package| GameApp { user, package })
        .collect()
}

/// Called only after a device is explicitly selected. Never switch Android users.
pub fn apps<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<Vec<GameApp>, String> {
    adb.check(device)?;
    let user = adb
        .text(&["-s", &device.serial, "shell", "am", "get-current-user"])?
        .parse::<u32>()
        .map_err(|_| "无法确认当前 Android 用户，请检查设备。")?;
    let packages = adb.text(&[
        "-s",
        &device.serial,
        "shell",
        "pm",
        "list",
        "packages",
        "--user",
        &user.to_string(),
    ])?;
    let apps = installed(user, &packages);
    if apps.is_empty() {
        return Err("当前用户下未找到受支持的 XXL 应用，请检查安装后重新选择设备。".into());
    }
    Ok(apps)
}

/// Android input goes to the foreground window, not a package. Refuse a tap,
/// swipe or key if a different app, user or an ambiguous foreground is reported.
pub struct AppTransport<'a, T> {
    pub adb: &'a Adb<T>,
    pub app: GameApp,
}

fn foreground_matches(output: &str, app: GameApp) -> bool {
    let mut found = false;
    let user = format!("u{}", app.user);
    for line in output.lines().map(str::trim).filter(|line| {
        line.starts_with("topResumedActivity=") || line.starts_with("mResumedActivity:")
    }) {
        if !line
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|w| {
                w[0] == user
                    && w[1]
                        .split_once('/')
                        .is_some_and(|(pkg, _)| pkg == app.package)
            })
        {
            return false;
        }
        found = true;
    }
    found
}

impl<T: Transport> AppTransport<'_, T> {
    pub fn check_foreground(&self, serial: &str) -> Result<(), String> {
        let output =
            self.adb
                .text(&["-s", serial, "shell", "dumpsys", "activity", "activities"])?;
        if !foreground_matches(&output, self.app) {
            return Err(format!(
                "无法确认所选应用在前台，请手动打开 XXL {} 并核对账号。",
                self.app.label()
            ));
        }
        Ok(())
    }
}

impl<T: Transport> Transport for AppTransport<'_, T> {
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        match args {
            ["-s", serial, "shell", "input", ..] => self.check_foreground(serial)?,
            ["-s", serial, "shell", "monkey", "-p", package, ..]
                if *package != self.app.package
                    || self
                        .adb
                        .text(&["-s", serial, "shell", "am", "get-current-user"])?
                        != self.app.user.to_string() =>
            {
                return Err("所选应用或 Android 用户已变化，请重新选择设备。".into());
            }
            _ => {}
        }
        self.adb.0.run(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_blocked_if_foreground_app_or_user_changes() {
        struct Probe(&'static str);
        impl Transport for Probe {
            fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
                assert_eq!(
                    args,
                    [
                        "-s",
                        "emulator-5554",
                        "shell",
                        "dumpsys",
                        "activity",
                        "activities"
                    ]
                );
                Ok(self.0.as_bytes().to_vec())
            }
        }
        let app = GameApp {
            user: 0,
            package: PACKAGE,
        };
        let tap = ["-s", "emulator-5554", "shell", "input", "tap", "5", "5"];
        for output in [
            "topResumedActivity=ActivityRecord{ab u0 com.nightfun.xxl.offline/.Main t2}",
            "mResumedActivity: ActivityRecord{ab u10 com.nightfun.xxlwoofia/.Main t3}",
            "  ActivityRecord{ab u0 com.nightfun.xxlwoofia/.Main t3}",
            "topResumedActivity=ActivityRecord{ab u0 com.nightfun.xxlwoofia.fake/.Main t3}",
        ] {
            let adb = Adb(Probe(output));
            let locked = AppTransport { adb: &adb, app };
            assert!(locked.run(&tap).is_err());
        }
        assert!(foreground_matches(
            "topResumedActivity=ActivityRecord{ab u0 com.nightfun.xxlwoofia/.Main t1}",
            app
        ));
    }

    #[test]
    fn two_apps_in_one_player_do_not_share_labels_or_an_implicit_choice() {
        let player = Instance {
            index: 0,
            created: Some(99),
            port: Some(16384),
            running: true,
            name: "sample".into(),
        };
        let apps = installed(0, "package:com.nightfun.xxlwoofia\npackage:com.nightfun.xxl.offline\npackage:com.nightfun.xxl.offline\npackage:com.nightfun.xxl.other");
        assert_eq!(apps.len(), 2);
        assert!(apps.iter().any(|app| app.package == PACKAGE));
        let official = GameApp {
            user: 0,
            package: PACKAGE,
        };
        let offline = GameApp {
            user: 0,
            package: OFFLINE_PACKAGE,
        };
        let key =
            |app: GameApp, player: &Instance| app.profile_key(Some(player), "127.0.0.1:16384");
        let mut profiles = DeviceProfiles::new();
        profiles.insert(key(official, &player), AccountKind::Large);
        profiles.insert(key(offline, &player), AccountKind::Small);
        let profiles: DeviceProfiles =
            serde_json::from_str(&serde_json::to_string(&profiles).unwrap()).unwrap();
        assert_eq!(
            saved_roles(&profiles, Some(&player), "127.0.0.1:16384"),
            " · 大号 / 小号"
        );
        assert_eq!(saved_roles(&profiles, None, "127.0.0.1:16384"), "");
        assert_eq!(profiles[&key(official, &player)], AccountKind::Large);
        assert_eq!(profiles[&key(offline, &player)], AccountKind::Small);
        assert!(!profiles.contains_key(&key(
            GameApp {
                user: 10,
                ..official
            },
            &player
        )));
        let moved = Instance {
            port: Some(16416),
            name: "renamed".into(),
            ..player.clone()
        };
        assert_eq!(key(official, &player), key(official, &moved));
        assert_ne!(
            key(official, &player),
            key(
                official,
                &Instance {
                    created: Some(100),
                    ..player.clone()
                }
            )
        );
    }
}
