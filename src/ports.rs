//! Discover loopback ADB endpoints without probing guessed ports.
use crate::adb::{Adb, Device, Program, Transport};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

pub struct Discovery {
    pub devices: Vec<Device>,
    pub instances: Vec<Instance>,
    pub failed: usize,
}

impl Discovery {
    /// Manual mode reads only the devices returned by the chosen ADB.
    pub fn manual(devices: Vec<Device>) -> Self {
        Self {
            devices,
            instances: Vec::new(),
            failed: 0,
        }
    }

    pub fn suggestion(&self) -> Option<u16> {
        let mut running = self.instances.iter().filter(|i| i.running);
        let only = running.next();
        if running.next().is_some() {
            return None;
        }
        match self.devices.as_slice() {
            [single] if self.failed == 0 => {
                let port = local_port(&single.serial)?;
                only.is_none_or(|i| i.port == Some(port)).then_some(port)
            }
            [] => only?.port,
            _ => None,
        }
    }
}

/// Names are for display only. A recreated player can reuse both an index and a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub index: u64,
    pub created: Option<u64>,
    pub name: String,
    pub running: bool,
    pub port: Option<u16>,
}

impl Instance {
    pub fn label(&self) -> String {
        format!("MuMu #{} {}", self.index, self.name)
            .trim_end()
            .to_owned()
    }

    pub fn device_index(&self, devices: &[Device]) -> Option<usize> {
        let port = self.port?;
        let mut matches = devices
            .iter()
            .enumerate()
            .filter(|(_, d)| local_port(&d.serial) == Some(port));
        let (index, device) = matches.next()?;
        (matches.next().is_none() && device.state == "device").then_some(index)
    }

    pub fn status(&self, devices: &[Device]) -> &'static str {
        if !self.running {
            "未启动"
        } else if self.device_index(devices).is_none() {
            "运行中 · 不可用"
        } else {
            "运行中"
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

pub(crate) fn parse_instances(data: &[u8]) -> Vec<Instance> {
    let text = String::from_utf8_lossy(data);
    let Ok(info) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    let parse = |row: &Value| -> Option<Instance> {
        let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.parse().ok());
        let index = number(&row["index"])?;
        let running = row["is_android_started"] == true && row["is_process_started"] != false;
        let port = if running && row["adb_host_ip"] == "127.0.0.1" {
            number(&row["adb_port"])
                .and_then(|v| u16::try_from(v).ok())
                .filter(|p| *p > 0)
        } else {
            None
        };
        let name = row["name"]
            .as_str()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect();
        let created = number(&row["created_timestamp"]).filter(|stamp| *stamp > 0);
        Some(Instance {
            index,
            name,
            created,
            port,
            running,
        })
    };
    let mut rows: Vec<_> = match &info {
        Value::Object(obj) if obj.contains_key("index") => parse(&info).into_iter().collect(),
        Value::Object(obj) => obj.values().filter_map(parse).collect(),
        Value::Array(rows) => rows.iter().filter_map(parse).collect(),
        _ => Vec::new(),
    };
    rows.sort_by_key(|i| i.index);
    // A repeated index or endpoint cannot identify a unique emulator.
    let mut indices = BTreeMap::new();
    let mut ports = BTreeMap::new();
    for row in &rows {
        *indices.entry(row.index).or_insert(0) += 1;
        if let Some(port) = row.port {
            *ports.entry(port).or_insert(0) += 1;
        }
    }
    for row in &mut rows {
        if indices[&row.index] > 1 || row.port.is_some_and(|p| ports[&p] > 1) {
            row.port = None;
        }
    }
    rows
}

fn instances(path: &Path) -> Vec<Instance> {
    #[cfg(windows)]
    if let Some(manager) = crate::adb::mumu_install()
        .filter(|install| install.adb == path)
        .and_then(|install| install.manager)
    {
        if let Ok(data) = Program(manager).run(&["info", "-v", "all"]) {
            return parse_instances(&data);
        }
    }
    #[cfg(not(windows))]
    let _ = path;
    Vec::new()
}

pub fn refresh(adb: &Adb<Program>) -> Result<Discovery, String> {
    match_devices(adb, instances(&adb.0 .0))
}

pub fn connect(adb: &Adb<Program>, port: &str) -> Result<Discovery, String> {
    let devices = adb.connect(port)?;
    Ok(Discovery {
        devices,
        instances: instances(&adb.0 .0),
        failed: 0,
    })
}

pub(crate) fn match_devices<T: Transport>(
    adb: &Adb<T>,
    instances: Vec<Instance>,
) -> Result<Discovery, String> {
    let mut devices = adb.devices()?;
    let mut failed = 0;
    for port in instances.iter().filter_map(|i| i.port) {
        if devices.iter().any(|d| local_port(&d.serial) == Some(port)) {
            continue;
        }
        match adb.connect(&port.to_string()) {
            Ok(list) => devices = list,
            Err(_) => failed += 1,
        }
    }
    Ok(Discovery {
        devices,
        instances,
        failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_retains_stopped_rows_and_rejects_ambiguous_endpoints() {
        let rows = parse_instances(br#"{
          "2":{"index":2,"name":"Ready","created_timestamp":991,"is_android_started":true,"adb_host_ip":"127.0.0.1","adb_port":"16416"},
          "1":{"index":"1","name":"Stopped","is_process_started":false},
          "4":{"index":4,"name":"Other","is_android_started":true,"adb_host_ip":"10.0.0.2","adb_port":4444}
        }"#);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].label(), "MuMu #1 Stopped");
        assert_eq!(rows[0].status(&[]), "未启动");
        assert_eq!(rows[1].port, Some(16416));
        assert_eq!(rows[2].port, None);
        let ready = Device {
            serial: "127.0.0.1:16416".into(),
            state: "device".into(),
            model: "sample".into(),
            transport: "7".into(),
        };
        assert_eq!(rows[1].device_index(std::slice::from_ref(&ready)), Some(0));
        assert_eq!(rows[1].device_index(&[ready.clone(), ready]), None);
        let dup = parse_instances(
            br#"[
          {"index":0,"is_android_started":true,"adb_host_ip":"127.0.0.1","adb_port":16384},
          {"index":1,"is_android_started":true,"adb_host_ip":"127.0.0.1","adb_port":16384}
        ]"#,
        );
        assert!(dup.iter().all(|i| i.port.is_none()));
    }

    #[test]
    fn one_listed_device_does_not_disambiguate_two_running_instances() {
        let mut discovery = Discovery::manual(vec![Device {
            serial: "127.0.0.1:16416".into(),
            state: "device".into(),
            model: String::new(),
            transport: "1".into(),
        }]);
        discovery.instances.push(Instance {
            index: 1,
            name: String::new(),
            created: None,
            running: true,
            port: Some(16416),
        });
        assert_eq!(discovery.suggestion(), Some(16416));
        discovery.instances.push(Instance {
            index: 4,
            name: String::new(),
            created: None,
            running: true,
            port: Some(16512),
        });
        assert_eq!(discovery.suggestion(), None);
        discovery.failed = 1;
        assert_eq!(discovery.suggestion(), None);
    }
}
