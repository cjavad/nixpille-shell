use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[zbus::proxy(
    interface = "net.reactivated.Fprint.Manager",
    default_service = "net.reactivated.Fprint",
    default_path = "/net/reactivated/Fprint/Manager"
)]
trait FprintManager {
    fn get_default_device(&self) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "net.reactivated.Fprint.Device",
    default_service = "net.reactivated.Fprint"
)]
trait FprintDevice {
    #[zbus(signal)]
    fn verify_status(&self, result: &str, done: bool) -> zbus::Result<()>;
}

/// Listens on the system D-Bus for fprintd VerifyStatus signals.
/// Sets `detected` to true as soon as the sensor engages (any signal).
pub fn wait_for_verify_signal(detected: Arc<AtomicBool>) {
    if let Err(e) = try_wait(&detected) {
        eprintln!("fprintd listener: {e}");
    }
}

fn try_wait(detected: &Arc<AtomicBool>) -> zbus::Result<()> {
    let conn = zbus::blocking::Connection::system()?;

    let manager = FprintManagerProxyBlocking::new(&conn)?;
    let device_path = manager.get_default_device()?;

    let device = FprintDeviceProxyBlocking::builder(&conn)
        .path(device_path)?
        .build()?;

    let mut signals = device.receive_verify_status()?;
    if signals.next().is_some() {
        detected.store(true, Ordering::Release);
    }

    Ok(())
}
