use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    path::PathBuf,
};

use clap::{Args, Subcommand};
use idevice::{
    IdeviceService, house_arrest::HouseArrestClient, installation_proxy::InstallationProxyClient,
    provider::IdeviceProvider, usbmuxd::UsbmuxdAddr,
};
use isideload::{
    sideload::install::install_app,
    util::{device::IdeviceInfo, keyring_storage::KeyringStorage},
};
use rootcause::{option_ext::OptionExt, prelude::*};
use zip::ZipArchive;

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
    /// Install a **SIGNED** .IPA to a device
    Install(InstallArgs),
}
#[derive(Debug, Args)]
pub(crate) struct InstallArgs {
    /// Optional UDID of the device to interact with. If not specified, the first connected device will be used.
    #[arg(short, long)]
    udid: Option<String>,
    /// Path to the .IPA file or .app bundle to install.
    ipa_path: String,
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
    Generate(GenerateArgs),
    /// List supported pairing apps on the iDevice
    ListApps,
    /// Place a pairing file into supported apps
    Place(PlaceArgs),
}

#[derive(Debug, Args)]
pub(crate) struct GenerateArgs {
    /// Path to output the pairing file to. If not specified, the pairing file will be printed to stdout
    #[arg(short, long)]
    output: Option<String>,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub(crate) struct PlaceArgs {
    /// The name of the app to place the pairing file into
    #[arg(short, long)]
    name: Option<String>,
    /// The bundle ID of the app to place the pairing file into
    #[arg(short, long)]
    bundle_id: Option<String>,
}

pub async fn run_device_command(args: &DeviceArgs) -> Result<(), Report> {
    match &args.action {
        DeviceAction::List => {
            let devs = get_devices().await?;
            for dev in devs {
                let provider = dev.to_provider(UsbmuxdAddr::from_env_var().unwrap(), "isidecli");
                let device_info = IdeviceInfo::from_device(&provider).await?;
                println!(
                    "{} (UDID: {}, iOS {})",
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
                PairAction::Generate(args) => {
                    if let Some(path) = &args.output {
                        std::fs::write(path, pairing_file)
                            .context("Failed to write pairing file")?;
                    } else {
                        let mut stdout = std::io::stdout().lock();
                        stdout.write_all(&pairing_file)?;
                        stdout.flush()?;
                    }
                }
                PairAction::Place(args) => {
                    let mut instproxy_client = InstallationProxyClient::connect(&provider).await?;
                    let apps = installed_pairing_apps(&mut instproxy_client).await?;
                    let app = if let Some(bundle_id) = &args.bundle_id {
                        apps.into_iter()
                            .find(|app| app.bundle_id == *bundle_id)
                            .ok_or_report()
                            .context(format!(
                                "No installed app found with bundle ID {}",
                                bundle_id
                            ))?
                    } else if let Some(name) = &args.name {
                        apps.into_iter()
                            .find(|app| app.name == *name)
                            .ok_or_report()
                            .context(format!("No installed app found with name {}", name))?
                    } else {
                        bail!("Either name or bundle id must be specified");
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
                PairAction::ListApps => {
                    let mut instproxy_client = InstallationProxyClient::connect(&provider).await?;
                    let apps = installed_pairing_apps(&mut instproxy_client).await?;
                    for app in apps {
                        println!(
                            "{} (Bundle ID: {}, File: {})",
                            app.name, app.bundle_id, app.path
                        );
                    }
                }
            }
        }
        DeviceAction::Install(args) => {
            let provider = get_provider(args.udid.clone()).await?;
            let ipa_path = PathBuf::from(&args.ipa_path);
            let app_path = if ipa_path.is_dir() {
                ipa_path
            } else {
                let temp_dir = env::temp_dir();
                let temp_path = temp_dir.join(
                    ipa_path
                        .file_name()
                        .ok_or_report()?
                        .to_string_lossy()
                        .to_string()
                        + "_extracted",
                );
                if temp_path.exists() {
                    fs::remove_dir_all(&temp_path)
                        .context("Failed to remove existing temporary directory")?;
                }
                fs::create_dir_all(&temp_path).context("Failed to create temporary directory")?;

                let file = File::open(&ipa_path).context("Failed to open application archive")?;
                let mut archive =
                    ZipArchive::new(file).context("Failed to open application archive")?;

                archive
                    .extract(&temp_path)
                    .context("Failed to extract application archive")?;

                let payload_folder = temp_path.join("Payload");
                if !payload_folder.exists() || !payload_folder.is_dir() {
                    bail!("Payload directory not found in IPA");
                }

                let app_dirs: Vec<_> = fs::read_dir(&payload_folder)
                    .context("Failed to read Payload directory")?
                    .filter_map(Result::ok)
                    .filter(|entry| entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false))
                    .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "app"))
                    .collect();

                if app_dirs.len() == 1 {
                    app_dirs[0].path()
                } else if app_dirs.is_empty() {
                    bail!("No .app directory found in Payload",);
                } else {
                    bail!("Multiple .app directories found in Payload",);
                }
            };
            install_app(&provider, &app_path, |progress| {
                print!("\rInstalling: {}%", progress);
                io::stdout().flush().unwrap();
            })
            .await?;
            println!();
            println!("App installed successfully");
        }
    }

    Ok(())
}
