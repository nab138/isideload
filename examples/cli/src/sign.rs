use std::{
    fs,
    path::{Path, PathBuf},
};

use clap::Args;
use isideload::{dev::devices::DevicesApi, util::device::IdeviceInfo};
use rootcause::{option_ext::OptionExt, prelude::*};

use crate::{
    auth::OptionalAuthArgs,
    sideload::ExtensionsBehaviorArg,
    utils::{account::get_sideloader, device::get_provider, zip::zip_dir},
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
    /// Optional UDID of the device, used to register the device if --register-device is specified and to sign apps like AltStore which require the device UDID. If --read-device is specified, this controls which device to read from.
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
    #[command(flatten)]
    output_args: OutputArgs,
    /// Write a signed .app bundle to the output path instead of a zipped .IPA
    #[arg(long, conflicts_with = "in_place")]
    no_compress: bool,
}

#[derive(Debug, Args)]
#[group(required = false, multiple = false)]
pub(crate) struct OutputArgs {
    /// Name/path to write the signed IPA to. If not specified, defaults to <app>-signed.ipa in the same directory as the input.
    #[arg(short, long)]
    output: Option<String>,
    /// Overwrite the existing, unsigned IPA with the signed file.
    #[arg(short, long)]
    in_place: bool,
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

    let (signed_path, _) = sideloader
        .sign_app(
            PathBuf::from(&args.ipa_path),
            None,
            None::<fn(f32) -> std::future::Ready<()>>,
            pairing_file.as_deref(),
            udid.as_deref(),
        )
        .await?;

    let output_path = if let Some(output) = &args.output_args.output {
        let mut output_path = PathBuf::from(output);
        let ipa_path = PathBuf::from(&args.ipa_path);
        if output_path.is_dir() {
            output_path.push(format!(
                "{}-signed.ipa",
                ipa_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or_report()?
            ));
        }
        output_path
    } else if args.output_args.in_place {
        PathBuf::from(&args.ipa_path)
    } else {
        let mut output_path = PathBuf::from(&args.ipa_path);
        output_path.set_file_name(format!(
            "{}-signed.ipa",
            output_path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_report()?
        ));
        output_path
    };

    if args.no_compress {
        fs::rename(&signed_path, &output_path)
            .context("Failed to move signed .app to output path")?;
    } else {
        let extracted_ipa_path = signed_path
            .parent()
            .filter(|parent| {
                parent
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("Payload"))
            })
            .and_then(Path::parent)
            .ok_or_report()
            .context(format!(
                "Could not locate extracted IPA root for {}",
                signed_path.display()
            ))?;

        zip_dir(extracted_ipa_path, &output_path).context("Failed to zip into .IPA")?;
    }

    println!("Signed app written to {}", output_path.display());

    Ok(())
}
