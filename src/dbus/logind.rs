//! logind D-Bus proxy. Enough to subscribe to `PrepareForSleep` and to
//! request session lock/unlock.

use zbus::proxy;

#[proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
pub trait LogindManager {
    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;

    fn lock_session(&self, session_id: &str) -> zbus::Result<()>;
    fn unlock_session(&self, session_id: &str) -> zbus::Result<()>;

    fn get_session(&self, session_id: &str) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
}
