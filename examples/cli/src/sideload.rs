use std::path::PathBuf;

use clap::Args;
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
    udid: Option<String>,
}

pub async fn run_sideload_command(args: &SideloadArgs) -> Result<(), Report> {
    let mut sideloader =
        get_sideloader(args.auth.email.clone(), args.auth.password.clone()).await?;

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
