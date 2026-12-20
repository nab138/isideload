use clap::Args;
use rootcause::prelude::*;

use crate::auth::OptionalAuthArgs;

#[derive(Debug, Args)]
pub(crate) struct SignArgs {
    #[command(flatten)]
    auth: OptionalAuthArgs,
    /// .IPA file to sign    
    ipa_path: Option<String>,
}

pub async fn run_sign_command(_: &SignArgs) -> Result<(), Report> {
    Ok(())
}
