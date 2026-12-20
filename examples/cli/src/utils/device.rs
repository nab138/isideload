use idevice::{
    provider::UsbmuxdProvider,
    usbmuxd::{UsbmuxdAddr, UsbmuxdConnection, UsbmuxdDevice},
};
use rootcause::prelude::*;

pub async fn get_provider(udid: Option<String>) -> Result<UsbmuxdProvider, Report> {
    let devs = get_devices().await?;

    if devs.is_empty() {
        bail!("No devices found");
    }

    let provider = if let Some(udid) = udid {
        let dev = devs.iter().find(|d| d.udid == udid);
        if let Some(dev) = dev {
            dev
        } else {
            bail!("Device not found: {}", udid);
        }
    } else {
        devs.first().unwrap()
    }
    .to_provider(UsbmuxdAddr::from_env_var().unwrap(), "isidecli");
    Ok(provider)
}

pub async fn get_devices() -> Result<Vec<UsbmuxdDevice>, Report> {
    let usbmuxd = UsbmuxdConnection::default().await;
    if usbmuxd.is_err() {
        bail!("Failed to connect to usbmuxd: {:?}", usbmuxd.err());
    }
    let mut usbmuxd = usbmuxd.unwrap();

    Ok(usbmuxd.get_devices().await?)
}
