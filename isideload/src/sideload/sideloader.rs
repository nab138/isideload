use crate::{
    dev::{
        app_groups::AppGroupsApi,
        app_ids::AppIdsApi,
        developer_session::DeveloperSession,
        device_type::DeveloperDeviceType,
        devices::DevicesApi,
        teams::{DeveloperTeam, TeamsApi},
        v1::capabilities::CapabilitiesApi,
    },
    sideload::{
        TeamSelection,
        application::{Application, SpecialApp},
        builder::{ExtensionsBehavior, ExtensionsBehaviorSelection, MaxCertsBehavior},
        cert_identity::CertificateIdentity,
        bundle::Bundle,
        entitlements::get_entitlements,
        sign,
    },
    util::{
        callbacks::{ExtensionsBehaviorCallback, MaxCertsCallback},
        device::IdeviceInfo,
        storage::SideloadingStorage,
    },
};

use apple_codesign_quick::{BundleInputs, macho};
use idevice::provider::IdeviceProvider;
#[cfg(feature = "install")]
use idevice::{IdeviceService, services::companion_proxy::CompanionProxy};
use rootcause::{option_ext::OptionExt, prelude::*};
use std::{collections::BTreeMap, path::PathBuf};
use tracing::{info, warn};

pub struct Sideloader<C: MaxCertsCallback, E: ExtensionsBehaviorCallback> {
    team_selection: TeamSelection,
    storage: Box<dyn SideloadingStorage>,
    dev_session: DeveloperSession,
    machine_name: String,
    apple_email: String,
    max_certs_behavior: MaxCertsBehavior<C>,
    extensions_behavior: ExtensionsBehaviorSelection<E>,
    delete_app_after_install: bool,
    team: Option<DeveloperTeam>,
}

impl<C: MaxCertsCallback, E: ExtensionsBehaviorCallback> Sideloader<C, E> {
    /// Construct a new `Sideloader` instance with the provided configuration
    ///
    /// See [`crate::sideload::SideloaderBuilder`] for more details and a more convenient way to construct a `Sideloader`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        dev_session: DeveloperSession,
        apple_email: String,
        team_selection: TeamSelection,
        max_certs_behavior: MaxCertsBehavior<C>,
        machine_name: String,
        storage: Box<dyn SideloadingStorage>,
        extensions_behavior: ExtensionsBehaviorSelection<E>,
        delete_app_after_install: bool,
    ) -> Self {
        Sideloader {
            team_selection,
            storage,
            dev_session,
            machine_name,
            apple_email,
            max_certs_behavior,
            extensions_behavior,
            delete_app_after_install,
            team: None,
        }
    }

    /// Sign the app at the provided path and return the path to the signed app bundle (in a temp dir). To sign and install, see [`Self::install_app`].
    /// `pairing_file` is the optional pairing file to be encrypted and placed in the bundle if installing AltStore.
    /// `device_udid` is the optional device UDID to be used for AltStore pairing file injection.
    pub async fn sign_app<F, Fut>(
        &mut self,
        app_path: PathBuf,
        team: Option<DeveloperTeam>,
        progress_callback: Option<F>,
        pairing_file: Option<&[u8]>,
        device_udid: Option<&str>,
    ) -> Result<(PathBuf, Option<SpecialApp>), Report>
    where
        F: Fn(f32) -> Fut,
        Fut: Future<Output = ()>,
    {
        let team = match team {
            Some(t) => t,
            None => self.get_team().await?,
        };
        let cert_identity = CertificateIdentity::retrieve(
            &self.machine_name,
            &self.apple_email,
            &mut self.dev_session,
            &team,
            self.storage.as_ref(),
            &self.max_certs_behavior,
        )
        .await
        .context("Failed to retrieve certificate identity")?;

        if let Some(callback) = &progress_callback {
            callback(0.1).await;
        }

        let mut app = Application::new(app_path)?;
        let special = app.get_special_app();

        let main_bundle_id = app.main_bundle_id()?;
        let main_app_name = app.main_app_name()?;
        let main_app_id_str = format!("{}.{}", main_bundle_id, team.team_id);
        app.update_bundle_id(&main_bundle_id, &main_app_id_str)?;
        let watch_bundle_ids = app.watch_bundle_ids();

        let extensions_behavior = self
            .extensions_behavior
            .behavior(app.bundle.app_extensions())
            .await?;
        let mut app_ids = app
            .register_app_ids(&extensions_behavior, &mut self.dev_session, &team)
            .await?;
        let main_app_id = match app_ids
            .iter()
            .find(|app_id| app_id.identifier == main_app_id_str)
        {
            Some(id) => id,
            None => {
                bail!(
                    "Main app ID {} not found in registered app IDs",
                    main_app_id_str
                );
            }
        }
        .clone();

        let group_identifier = format!(
            "group.{}",
            if Some(SpecialApp::SideStoreLc) == special {
                format!("com.SideStore.SideStore.{}", team.team_id)
            } else {
                main_app_id_str.clone()
            }
        );

        let app_group = self
            .dev_session
            .ensure_app_group(&team, &main_app_name, &group_identifier, None)
            .await?;

        let extensions = app.bundle.app_extensions();

        for app_id in app_ids.iter_mut() {
            if watch_bundle_ids.contains(&app_id.identifier) { continue; }
            // TODO: Parse groups from entitlements and add them properly.
            // TODO: The app group entitlement is being enabled twice right now if it is specified in the macho
            // TODO: This works and I have more important things to do right now so I will come back to it later
            app_id
                .ensure_group_feature(&mut self.dev_session, &team)
                .await?;

            self.dev_session
                .assign_app_group(&team, &app_group, app_id, None)
                .await?;

            let macho = if app_id.identifier == main_app_id.identifier {
                app.bundle.executable()
            } else {
                extensions
                    .iter()
                    .find(|b| b.bundle_identifier() == Some(&app_id.identifier))
                    .ok_or_report()?
                    .executable()
            }
            .ok_or_report()?;
            if let Ok(e) = macho::read_macho_entitlements(&macho) {
                if let Some(e) = e {
                    self.dev_session
                        .v1_apply_capabilities_for_entitlements(&team, app_id, &e)
                        .await?;
                }
            } else {
                warn!("Failed to read entitlements from {}", app_id.identifier);
            }
        }

        if let Some(callback) = &progress_callback {
            callback(0.15).await;
        }

        info!("App IDs configured");

        app.apply_special_app_behavior(
            &special,
            &group_identifier,
            &cert_identity,
            pairing_file,
            device_udid,
        )
        .await
        .context("Failed to modify app bundle")?;

        let main_provisioning_profile = self
            .dev_session
            .download_team_provisioning_profile(&team, &main_app_id, None)
            .await?;

        let mut provisioning_profiles: BTreeMap<PathBuf, BundleInputs> = BTreeMap::new();
        let bundles = app.bundle.collect_app_id_bundles();
        for bundle in bundles {
            let bundle_id = bundle.bundle_identifier().ok_or_report()?;
            let is_watch = watch_bundle_ids.contains(bundle_id);
            let reuse_main = !is_watch && matches!(extensions_behavior, ExtensionsBehavior::ReuseMain);
            let profile = if bundle_id == main_app_id.identifier || reuse_main {
                main_provisioning_profile.clone()
            } else {
                let id = app_ids.iter().find(|id| id.identifier == bundle_id).ok_or_report()?;
                self.dev_session.download_team_provisioning_profile(
                    &team, id, if is_watch { Some(DeveloperDeviceType::Watchos) } else { None }
                ).await.context(format!("Failed to download provisioning profile for {}", bundle_id))?
            };
            let entitlements = if reuse_main {
                get_entitlements(&team.team_id, &app.bundle, &profile)?
            } else {
                get_entitlements(&team.team_id, bundle, &profile)?
            };
            provisioning_profiles.insert(
                bundle.bundle_dir.strip_prefix(&app.bundle.bundle_dir)?.to_path_buf(),
                BundleInputs { entitlements, profile: Some(profile.encoded_profile.as_ref().to_vec()) },
            );
        }

        if let Some(callback) = &progress_callback {
            callback(0.2).await;
        }

        info!("Acquired provisioning profile");

        app.bundle.write_info_recursive()?;

        if let Some(callback) = &progress_callback {
            callback(0.3).await;
        }

        sign::sign(
            &mut app,
            &cert_identity,
            &main_provisioning_profile,
            provisioning_profiles,
            progress_callback,
        )
        .await
        .context("Failed to sign app")?;

        info!("App signed!");

        Ok((app.bundle.bundle_dir.clone(), special))
    }

    #[cfg(feature = "install")]
    /// Sign and install an app to a device.
    /// This is more intended to be a helper function for simple use cases, for more complex scenarios you should call `sign_app` and `install_app` separately.
    /// `pairing_file` is the optional pairing file to be encrypted and placed in the bundle if installing AltStore.
    /// `device_udid` is the optional device UDID to be used for AltStore pairing file injection.
    pub async fn install_app<F, Fut>(
        &mut self,
        device_provider: &impl IdeviceProvider,
        app_path: PathBuf,
        progress_callback: Option<F>,
        pairing_file: Option<&[u8]>,
    ) -> Result<Option<SpecialApp>, Report>
    where
        F: Fn(f32) -> Fut,
        Fut: Future<Output = ()>,
    {
        let device_info = IdeviceInfo::from_device(device_provider).await?;

        let team = self.get_team().await?;
        self.dev_session
            .ensure_device_registered(&team, &device_info.name, &device_info.udid, None)
            .await?;

        let app = Application::new(app_path.clone())?;
        let has_watch = !app.bundle.watch_apps().is_empty();
        let app_path = app.bundle.bundle_dir.clone();
        if has_watch {
        let mut provisioning_companion_proxy = CompanionProxy::connect(device_provider)
            .await
            .context("Failed to connect to Apple Watch companion proxy")?;

        let paired_watches = provisioning_companion_proxy
            .get_device_registry()
            .await
            .context("Failed to list paired Apple Watch devices")?;

        for watch_udid in paired_watches {
            let watch_name = provisioning_companion_proxy
                .get_value(&watch_udid, "DeviceName")
                .await
                .ok()
                .and_then(|value| value.as_string().map(str::to_string))
                .unwrap_or_else(|| "Apple Watch".to_string());

            self.dev_session
                .ensure_device_registered(
                    &team,
                    &watch_name,
                    &watch_udid,
                    Some(DeveloperDeviceType::Watchos),
                )
                .await
                .context("Failed to register paired Apple Watch as a development device")?;
        }

        drop(provisioning_companion_proxy);

        }

        let (signed_app_path, special_app) = self
            .sign_app(
                app_path,
                Some(team),
                progress_callback,
                pairing_file,
                Some(&device_info.udid),
            )
            .await?;

        info!("Transferring App...");

        let last_logged_progress = std::sync::Arc::new(std::sync::Mutex::new(0));
        crate::sideload::install::install_app(device_provider, &signed_app_path, |progress| {
            let mut last_progress = last_logged_progress.lock().unwrap();
            if progress >= *last_progress + 10 {
                *last_progress = progress;
                info!("Installing: {}%", progress);
            }
        })
        .await
        .context("Failed to install app on device")?;

        let signed_bundle = Bundle::new(signed_app_path.clone())?;
        let watch_apps = signed_bundle.watch_apps().to_vec();

        if !watch_apps.is_empty() {
            info!("Installing Apple Watch companion app...");
            crate::sideload::watch_install::install_watch_apps(
                device_provider,
                &watch_apps,
                &self.machine_name,
                |progress| {
                    info!("Installing Apple Watch app: {}%", progress);
                },
            )
            .await
            .context("Failed to install Apple Watch companion app")?;
        }

        if self.delete_app_after_install
            && let Err(e) = isideload_vfs::fs::remove_dir_all(signed_app_path)
        {
            tracing::warn!("Failed to remove temporary signed app file: {}", e);
        }

        Ok(special_app)
    }

    /// Get the developer team according to the configured team selection behavior
    pub async fn get_team(&mut self) -> Result<DeveloperTeam, Report> {
        if let Some(team) = &self.team {
            return Ok(team.clone());
        }
        let teams = self.dev_session.list_teams().await?;
        let team = match teams.len() {
            0 => {
                bail!("No developer teams available")
            }
            1 => teams.into_iter().next().ok_or_report()?,
            _ => {
                info!(
                    "Multiple developer teams found, {} as per configuration",
                    self.team_selection
                );
                match &self.team_selection {
                    TeamSelection::First => teams.into_iter().next().ok_or_report()?,
                    TeamSelection::PromptOnce(prompt_fn)
                    | TeamSelection::PromptAlways(prompt_fn) => {
                        let selection =
                            prompt_fn(&teams).ok_or_else(|| report!("No team selected"))?;
                        teams
                            .into_iter()
                            .find(|t| t.team_id == selection)
                            .ok_or_else(|| report!("No team found with ID {}", selection))?
                    }
                }
            }
        };
        if !matches!(&self.team_selection, TeamSelection::PromptAlways(_)) {
            self.team = Some(team.clone());
        }
        Ok(team)
    }

    pub fn get_dev_session(&mut self) -> &mut DeveloperSession {
        &mut self.dev_session
    }

    pub fn get_email(&self) -> &str {
        &self.apple_email
    }
}
