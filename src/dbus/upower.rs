//! UPower D-Bus proxies. Used by `shelld` to subscribe to battery
//! `PropertiesChanged` and forward notifications / `com.nixpille.Shell1`
//! signals.

use zbus::Connection;
use zbus::proxy;

#[proxy(
    interface = "org.freedesktop.UPower",
    default_service = "org.freedesktop.UPower",
    default_path = "/org/freedesktop/UPower"
)]
pub trait UPower {
    fn enumerate_devices(&self) -> zbus::Result<Vec<zbus::zvariant::OwnedObjectPath>>;

    fn get_display_device(&self) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;

    #[zbus(property)]
    fn on_battery(&self) -> zbus::Result<bool>;
}

#[proxy(
    interface = "org.freedesktop.UPower.Device",
    default_service = "org.freedesktop.UPower"
)]
pub trait UPowerDevice {
    #[zbus(property)]
    fn percentage(&self) -> zbus::Result<f64>;

    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn is_present(&self) -> zbus::Result<bool>;

    #[zbus(property)]
    fn time_to_empty(&self) -> zbus::Result<i64>;

    #[zbus(property)]
    fn icon_name(&self) -> zbus::Result<String>;
}

/// Snapshot of the display (aggregate) battery device.
#[derive(Clone, Debug)]
pub struct BatterySnapshot {
    pub percentage: f64,
    pub state: BatteryState,
    #[allow(dead_code)]
    pub time_to_empty_secs: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryState {
    Unknown,
    Charging,
    Discharging,
    Empty,
    FullyCharged,
    PendingCharge,
    PendingDischarge,
}

impl From<u32> for BatteryState {
    fn from(v: u32) -> Self {
        match v {
            1 => Self::Charging,
            2 => Self::Discharging,
            3 => Self::Empty,
            4 => Self::FullyCharged,
            5 => Self::PendingCharge,
            6 => Self::PendingDischarge,
            _ => Self::Unknown,
        }
    }
}

pub async fn display_device(conn: &Connection) -> zbus::Result<UPowerDeviceProxy<'static>> {
    let upower = UPowerProxy::new(conn).await?;
    let path = upower.get_display_device().await?;
    UPowerDeviceProxy::builder(conn)
        .path(path)?
        .build()
        .await
}

pub async fn snapshot(device: &UPowerDeviceProxy<'_>) -> zbus::Result<BatterySnapshot> {
    Ok(BatterySnapshot {
        percentage: device.percentage().await?,
        state: device.state().await?.into(),
        time_to_empty_secs: device.time_to_empty().await?,
    })
}
