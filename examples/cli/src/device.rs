use std::io::Write;

use clap::{Args, Subcommand};
use idevice::{
    IdeviceService, house_arrest::HouseArrestClient, installation_proxy::InstallationProxyClient,
    provider::IdeviceProvider, usbmuxd::UsbmuxdAddr,
};
use isideload::util::{device::IdeviceInfo, keyring_storage::KeyringStorage};
use rootcause::{option_ext::OptionExt, prelude::*};

use crate::utils::{
    account::SERVICE_NAME,
    device::{get_devices, get_provider},
    pairing::pairing_file,
    place_pairing::{installed_pairing_apps, place_file},
};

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
    /// Pairing file (RPPairing and Lockdown) management for connected devices
    Pair(PairArgs),
}
#[derive(Debug, Args)]
pub(crate) struct PairArgs {
    /// Optional UDID of the device to interact with. If not specified, the first connected device will be used.
    #[arg(short, long)]
    udid: Option<String>,
    /// Include rppairing in the pairing file (iOS 17.4+ only, will be ignored on older versions)
    #[arg(short, long, default_value_t = true)]
    rppairing: bool,
    /// Include lockdown in the pairing file
    #[arg(short, long, default_value_t = true)]
    lockdown: bool,
    #[command(subcommand)]
    action: PairAction,
}

#[derive(Debug, Subcommand)]
enum PairAction {
    /// Generate a pairing file and output it to stdout or disk
    GeneratePairingFile(GeneratePairingArgs),
    /// List supported pairing apps on the iDevice
    ListPairingApps,
    /// Place a pairing file into supported apps
    PlacePairingFile(PlacePairingArgs),
}

#[derive(Debug, Args)]
pub(crate) struct GeneratePairingArgs {
    /// Path to output the pairing file to. If not specified, the pairing file will be printed to stdout
    #[arg(short, long)]
    output: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct PlacePairingArgs {
    /// The name of the app to place the pairing file into
    #[arg(short = 'n', long)]
    app_name: Option<String>,
    /// The bundle ID of the app to place the pairing file into
    #[arg(short = 'b', long)]
    app_bundle_id: Option<String>,
}

pub async fn run_device_command(args: &DeviceArgs) -> Result<(), Report> {
    match &args.action {
        DeviceAction::List => {
            let devs = get_devices().await?;
            for dev in devs {
                let provider = dev.to_provider(UsbmuxdAddr::from_env_var().unwrap(), "isidecli");
                let device_info = IdeviceInfo::from_device(&provider).await?;
                println!(
                    "Name: {}, UDID: {} (iOS {})",
                    device_info.name, device_info.udid, device_info.version
                );
            }
        }
        DeviceAction::Pair(args) => {
            let provider = get_provider(args.udid.clone()).await?;
            let device_info = IdeviceInfo::from_device(&provider).await?;
            let storage = KeyringStorage::new(SERVICE_NAME.to_string());
            let pairing = provider
                .get_pairing_file()
                .await
                .context("Failed to get lockdown pairing file")?;
            let pairing_file = pairing_file(
                &storage,
                pairing,
                &provider,
                &device_info,
                args.rppairing,
                args.lockdown,
            )
            .await?;

            match &args.action {
                PairAction::GeneratePairingFile(args) => {
                    if let Some(path) = &args.output {
                        std::fs::write(path, pairing_file)
                            .context("Failed to write pairing file")?;
                    } else {
                        let mut stdout = std::io::stdout().lock();
                        stdout.write_all(&pairing_file)?;
                        stdout.flush()?;
                    }
                }
                PairAction::PlacePairingFile(args) => {
                    let mut instproxy_client = InstallationProxyClient::connect(&provider).await?;
                    let apps = installed_pairing_apps(&mut instproxy_client).await?;
                    let app = if let Some(bundle_id) = &args.app_bundle_id {
                        apps.into_iter()
                            .find(|app| app.bundle_id == *bundle_id)
                            .ok_or_report()
                            .context(format!(
                                "No installed app found with bundle ID {}",
                                bundle_id
                            ))?
                    } else if let Some(name) = &args.app_name {
                        apps.into_iter()
                            .find(|app| app.name == *name)
                            .ok_or_report()
                            .context(format!("No installed app found with name {}", name))?
                    } else {
                        return Err(report!(
                            "Either --app-name or --app-bundle-id must be specified"
                        ));
                    };
                    let house_arrest_client = HouseArrestClient::connect(&provider).await?;
                    place_file(
                        &pairing_file,
                        house_arrest_client,
                        &app.bundle_id,
                        &app.path,
                    )
                    .await?;
                    println!(
                        "Pairing file placed into app {} (bundle ID: {})",
                        app.name, app.bundle_id
                    );
                }
                PairAction::ListPairingApps => {
                    let mut instproxy_client = InstallationProxyClient::connect(&provider).await?;
                    let apps = installed_pairing_apps(&mut instproxy_client).await?;
                    for app in apps {
                        println!(
                            "{}: Bundle ID: {} (File: {})",
                            app.name, app.bundle_id, app.path
                        );
                    }
                }
            }
        }
    }

    Ok(())
}
