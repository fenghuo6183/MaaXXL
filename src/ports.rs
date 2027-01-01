//! Discover loopback ADB endpoints without probing guessed ports.
use crate::adb::{Adb, Device, Program, Transport};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

pub struct Discovery {
    pub devices: Vec<Device>,
    pub names: BTreeMap<u16, String>,
    pub failed: usize,
}

impl Discovery {
    /// Manual mode reads only the devices returned by the chosen ADB.
    pub fn manual(devices: Vec<Device>) -> Self {
        Self {
            devices,
            names: BTreeMap::new(),
            failed: 0,
        }
    }

    pub fn suggestion(&self) -> Option<u16> {
        match self.devices.as_slice() {
            [single] if self.names.len() <= 1 && self.failed == 0 => local_port(&single.serial),
            [] if self.names.len() == 1 => self.names.keys().next().copied(),
            _ => None,
        }
    }
}

pub fn local_port(serial: &str) -> Option<u16> {
    ["127.0.0.1:", "localhost:", "[::1]:"]
        .iter()
        .find_map(|prefix| serial.strip_prefix(prefix).and_then(crate::adb::parse_port))
}

// Only the registered MuMu install is eligible for automatic invocation.
// Do not trust a similarly named executable next to an arbitrary user-selected ADB.
pub fn is_mumu(path: &Path) -> bool {
    #[cfg(windows)]
    {
        crate::adb::mumu_install().is_some_and(|install| install.adb == path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

pub(crate) fn parse(data: &[u8]) -> BTreeMap<u16, String> {
    let mut ports = BTreeMap::new();
    let text = String::from_utf8_lossy(data);
    let Ok(info) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return ports;
    };
    let add = |row: &Value| -> Option<(u16, String)> {
        if row["is_android_started"] != true
            || row["adb_host_ip"] != "127.0.0.1"
            || row["is_process_started"] == false
        {
            return None;
        }
        let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.parse().ok());
        let port = u16::try_from(number(&row["adb_port"])?)
            .ok()
            .filter(|p| *p > 0)?;
        let index = number(&row["index"])?;
        let name: String = row["name"]
            .as_str()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect();
        Some((port, format!("MuMu #{index} {name}").trim_end().to_owned()))
    };
    match &info {
        Value::Object(obj) if obj.contains_key("adb_port") => ports.extend(add(&info)),
        Value::Object(obj) => ports.extend(obj.values().filter_map(add)),
        Value::Array(rows) => ports.extend(rows.iter().filter_map(add)),
        _ => {}
    }
    ports
}

fn instances(path: &Path) -> BTreeMap<u16, String> {
    #[cfg(windows)]
    if let Some(manager) = crate::adb::mumu_install()
        .filter(|install| install.adb == path)
        .and_then(|install| install.manager)
    {
        if let Ok(data) = Program(manager).run(&["info", "-v", "all"]) {
            return parse(&data);
        }
    }
    #[cfg(not(windows))]
    let _ = path;
    BTreeMap::new()
}

pub fn refresh(adb: &Adb<Program>) -> Result<Discovery, String> {
    match_devices(adb, instances(&adb.0 .0))
}

pub fn connect(adb: &Adb<Program>, port: &str) -> Result<Discovery, String> {
    let devices = adb.connect(port)?;
    Ok(Discovery {
        devices,
        names: instances(&adb.0 .0),
        failed: 0,
    })
}

pub(crate) fn match_devices<T: Transport>(
    adb: &Adb<T>,
    names: BTreeMap<u16, String>,
) -> Result<Discovery, String> {
    let mut devices = adb.devices()?;
    let mut failed = 0;
    for port in names.keys() {
        if devices.iter().any(|d| local_port(&d.serial) == Some(*port)) {
            continue;
        }
        match adb.connect(&port.to_string()) {
            Ok(list) => devices = list,
            Err(_) => failed += 1,
        }
    }
    Ok(Discovery {
        devices,
        names,
        failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_listed_device_does_not_disambiguate_two_running_instances() {
        let mut discovery = Discovery::manual(vec![Device {
            serial: "127.0.0.1:16416".into(),
            state: "device".into(),
            model: String::new(),
            transport: "1".into(),
        }]);
        discovery.names.insert(16416, "MuMu #1".into());
        assert_eq!(discovery.suggestion(), Some(16416));
        discovery.names.insert(16512, "MuMu #4".into());
        assert_eq!(discovery.suggestion(), None);
        discovery.failed = 1;
        assert_eq!(discovery.suggestion(), None);
    }
}
