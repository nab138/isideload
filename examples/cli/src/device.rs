use clap::{Args, Subcommand};
use rootcause::prelude::*;

#[derive(Debug, Args)]
pub(crate) struct DeviceArgs {
    /// Optional UDID of the device to interact with. If not specified, the first connected device will be used.
    #[arg(short, long)]
    udid: Option<String>,
    #[command(subcommand)]
    action: DeviceAction,
}

#[derive(Debug, Subcommand)]
enum DeviceAction {
    /// List all connected Devices
    List,
    /// Place a pairing file into supported apps
    PlacePairing,
}

pub async fn run_device_command(_: &DeviceArgs) -> Result<(), Report> {
    Ok(())
}
