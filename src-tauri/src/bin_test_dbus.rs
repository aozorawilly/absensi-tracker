use zbus::Connection;
use zbus::proxy;

#[proxy(
    interface = "org.freedesktop.DBus.Properties",
    default_service = "org.a11y.Bus",
    default_path = "/org/a11y/bus"
)]
trait Properties {
    fn get(&self, interface_name: &str, property_name: &str) -> zbus::Result<zbus::zvariant::OwnedValue>;
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::session().await?;
    let proxy = PropertiesProxy::new(&conn).await?;
    
    let is_enabled = proxy.get("org.a11y.Status", "IsEnabled").await;
    match is_enabled {
        Ok(v) => {
            let enabled: bool = v.try_into()?;
            println!("IsEnabled: {}", enabled);
        }
        Err(e) => println!("Error getting IsEnabled: {:?}", e),
    }
    
    Ok(())
}
