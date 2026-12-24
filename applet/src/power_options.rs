use zbus::Connection;
use cosmic_login1_zbus::{manager::ManagerProxy, session::SessionProxy};

use crate::{cosmic_session::CosmicSessionProxy, session_manager::SessionManagerProxy};

pub async fn restart() -> zbus::Result<()> {
    let connection = Connection::system().await?;
    let manager_proxy = ManagerProxy::new(&connection).await?;
    manager_proxy.reboot(true).await
}

pub async fn shutdown() -> zbus::Result<()> {
    let connection = Connection::system().await?;
    let manager_proxy = ManagerProxy::new(&connection).await?;
    manager_proxy.power_off(true).await
}

pub async fn suspend() -> zbus::Result<()> {
    let connection = Connection::system().await?;
    let manager_proxy = ManagerProxy::new(&connection).await?;
    manager_proxy.suspend(true).await
}

pub async fn lock() -> zbus::Result<()> {
    let connection = Connection::system().await?;
    let manager_proxy = ManagerProxy::new(&connection).await?;
    // WMDE: lock the session this process runs in. Upstream locks every session of the user that
    // is not of type "tty", but it is the greeter that sets the type, so a session logged in
    // automatically is a "tty" one and was never locked. logind finds the session by the cgroup:
    // the panel and its applets stay in that of the session, wmde-session does not move them out.
    let session_path = manager_proxy.get_session_by_PID(std::process::id()).await?;
    let session = SessionProxy::builder(&connection)
        .path(session_path)
        .build()
        .await?;
    session.lock().await
}

pub async fn log_out() -> zbus::Result<()> {
    // TODO: Fix imports
    let session_type = std::env::var("XDG_CURRENT_DESKTOP").ok();
    let connection = Connection::session().await?;
    match session_type.as_ref().map(|s| s.trim()) {
        Some("pop:GNOME") => {
            let manager_proxy = SessionManagerProxy::new(&connection).await?;
            manager_proxy.logout(0).await?;
        }
        // By default assume WMDE
        _ => {
            let cosmic_session = CosmicSessionProxy::new(&connection).await?;
            cosmic_session.exit().await?;
        }
    }
    Ok(())
}