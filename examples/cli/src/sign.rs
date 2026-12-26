use std::{fs, path::PathBuf};

use clap::Args;
use isideload::{dev::devices::DevicesApi, util::device::IdeviceInfo};
use rootcause::{option_ext::OptionExt, prelude::*};

use crate::{
    auth::OptionalAuthArgs,
    sideload::ExtensionsBehaviorArg,
    utils::{account::get_sideloader, device::get_provider},
};

#[derive(Debug, Args)]
pub(crate) struct SignArgs {
    #[command(flatten)]
    auth: OptionalAuthArgs,
    /// .IPA file to sign    
    ipa_path: String,
    /// If specified, the device will be registered if it is not already registered. This must be done once for all devices that you wish to install the signed app on, but is automatically done when you use the `sideload` command.
    #[arg(short, long, default_value_t = false)]
    register_device: bool,
    /// Read device info (UDID and name to register the device and/or sign apps like AltStore) from a connected device. Will be read from the first connected device if no UDID is specified.
    #[arg(short = 'd', long, default_value_t = false)]
    read_device: bool,
    /// Optional UDID of the device, used to register the device if --register-device is specified and to sign apps like AltStore which require the device UDID.
    #[arg(short, long)]
    udid: Option<String>,
    /// Optional device name, used to register the device if --register-device is specified. Find with the `devices list` command.
    #[arg(short = 'n', long)]
    device_name: Option<String>,
    /// Optional pairing file to sign apps like AltStore which want the pairing file embedded in the .IPA
    #[arg(short = 'f', long)]
    pairing_file_path: Option<String>,
    /// Behavior used when an app contains sub bundles
    #[arg(short = 'x', long, value_enum, default_value_t = ExtensionsBehaviorArg::RegisterAll)]
    extensions_behavior: ExtensionsBehaviorArg,
}

pub async fn run_sign_command(args: &SignArgs) -> Result<(), Report> {
    let mut sideloader = get_sideloader(
        args.auth.email.clone(),
        args.auth.password.clone(),
        args.extensions_behavior.to_extensions_behavior(),
        &args.auth.anisette_server,
    )
    .await?;

    let (name, udid) = if args.read_device {
        let device_provider = get_provider(args.udid.clone()).await?;
        let device_info = IdeviceInfo::from_device(&device_provider).await?;
        (Some(device_info.name), Some(device_info.udid))
    } else {
        (args.device_name.clone(), args.udid.clone())
    };

    if args.register_device {
        let name = name.ok_or_report().context(
            "Device name must be specified (or read from device, --read-device) to register device",
        )?;
        let udid = udid.clone().ok_or_report().context(
            "Device UDID must be specified (or read from device, --read-device) to register device",
        )?;
        let team = sideloader.get_team().await?;
        sideloader
            .get_dev_session()
            .ensure_device_registered(&team, &name, &udid, None)
            .await?;
    }

    let pairing_file: Option<Vec<u8>> = args
        .pairing_file_path
        .as_ref()
        .map(|path| {
            fs::read(PathBuf::from(path)).context("Failed to read pairing file from specified path")
        })
        .transpose()?;

    sideloader
        .sign_app(
            PathBuf::from(&args.ipa_path),
            None,
            None::<fn(f32) -> std::future::Ready<()>>,
            pairing_file.as_deref(),
            udid.as_deref(),
        )
        .await?;

    println!("App signed successfully");

    Ok(())
}
