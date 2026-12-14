use std::{collections::BTreeMap, path::PathBuf};

use apple_codesign_quick::{
    Bundle, BundleInputs, BundleSigner, ProvisioningProfile, RustCryptoCmsSigner, SigningIdentity,
};

use rootcause::prelude::*;

use crate::{
    dev::app_ids::Profile,
    sideload::{application::Application, cert_identity::CertificateIdentity},
};

pub async fn sign<F, Fut>(
    app: &mut Application,
    cert_identity: &CertificateIdentity,
    main_provisioning_profile: &Profile,
    all_profiles: BTreeMap<PathBuf, BundleInputs>,
    progress_callback: Option<F>,
) -> Result<(), Report>
where
    F: Fn(f32) -> Fut,
    Fut: Future<Output = ()>,
{
    let profile = ProvisioningProfile::parse(main_provisioning_profile.encoded_profile.as_ref())?;
    let certificate_chain = cert_identity.profile_to_certificate_chain(&profile)?;

    let signer = RustCryptoCmsSigner::new(
        cert_identity.private_key.clone(),
        cert_identity.certificate.clone(),
        certificate_chain,
    );
    let identity = SigningIdentity::certificate(&signer)?;

    let mut bundle = Bundle::open(&app.bundle.bundle_dir)?;

    if let Some(callback) = &progress_callback {
        callback(0.4).await;
    }

    let signer = BundleSigner {
        identity,
        bundles: all_profiles,
    };

    if let Some(callback) = &progress_callback {
        callback(0.5).await;
    }

    Ok(signer.sign(&mut bundle)?)
}
