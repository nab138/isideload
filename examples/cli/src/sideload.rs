use std::path::PathBuf;

use clap::{Args, ValueEnum};
use isideload::sideload::builder::ExtensionsBehavior;
use rootcause::prelude::*;

use crate::{
    auth::OptionalAuthArgs,
    utils::{account::get_sideloader, device::get_provider},
};

#[derive(Debug, Args)]
pub(crate) struct SideloadArgs {
    #[command(flatten)]
    auth: OptionalAuthArgs,
    /// .IPA file to sideload    
    ipa_path: String,
    /// Optional UDID of the device to interact with. If not specified, the first connected device will be used.
    #[arg(short, long)]
    udid: Option<String>,
    /// Behavior used when an app contains sub bundles
    #[arg(short = 'x', long, value_enum, default_value_t = ExtensionsBehaviorArg::RegisterAll)]
    extensions_behavior: ExtensionsBehaviorArg,
}

#[derive(Debug, Clone, ValueEnum)]
pub enum ExtensionsBehaviorArg {
    /// Use the main app id/profile for all sub-bundles
    ReuseMain,
    /// Create separate app ids/profiles for each sub-bundle
    RegisterAll,
    // Remove all sub-bundles
    // RemoveExtensions,
}

impl ExtensionsBehaviorArg {
    pub fn to_extensions_behavior(&self) -> ExtensionsBehavior {
        match self {
            ExtensionsBehaviorArg::ReuseMain => ExtensionsBehavior::ReuseMain,
            ExtensionsBehaviorArg::RegisterAll => ExtensionsBehavior::RegisterAll,
        }
    }
}

pub async fn run_sideload_command(args: &SideloadArgs) -> Result<(), Report> {
    let mut sideloader = get_sideloader(
        args.auth.email.clone(),
        args.auth.password.clone(),
        args.extensions_behavior.to_extensions_behavior(),
        &args.auth.anisette_server,
    )
    .await?;

    let provider = get_provider(args.udid.clone()).await?;

    sideloader
        .install_app(
            &provider,
            PathBuf::from(&args.ipa_path),
            None::<fn(f32) -> std::future::Ready<()>>,
            None,
        )
        .await?;

    println!("App installed successfully");

    Ok(())
}
