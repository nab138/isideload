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

    let signer_cms = RustCryptoCmsSigner::new(
        cert_identity.private_key.clone(),
        cert_identity.certificate.clone(),
        certificate_chain,
    );
    let identity = SigningIdentity::certificate(&signer_cms)?;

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

    // Sign Watch companions with paths relative to their own bundle root.
    for watch_app in app.bundle.watch_apps() {
        let prefix = watch_app.bundle_dir.strip_prefix(&app.bundle.bundle_dir)?;
        let mut watch_bundle = Bundle::open(&watch_app.bundle_dir)?;
        let watch_inputs = signer.bundles.iter()
            .filter_map(|(path, inputs)| path.strip_prefix(prefix).ok()
                .map(|relative| (relative.to_path_buf(), inputs.clone())))
            .collect();
        let watch_signer = BundleSigner {
            identity: SigningIdentity::certificate(&signer_cms)?,
            bundles: watch_inputs,
        };
        watch_signer.sign(&mut watch_bundle)?;
    }
    Ok(signer.sign(&mut bundle)?)
}
