use super::super::rest_clients::azure_devops::AzureDevOps;
use super::agents::{base64_basic, resolve_command, ProcessTree};
use crate::{Factory, Result};
use anyhow::{ensure, Context};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::process::Command;

pub(crate) struct AzureGitDirectory {
    workspace: PathBuf,
    control: PathBuf,
    retain: bool,
    publication: bool,
}

impl AzureGitDirectory {
    pub(crate) fn fresh_preparation(factory: &Factory, workspace: &Path) -> Result<Self> {
        ensure!(
            workspace.parent() == Some(factory.root.join("workspaces").as_path()),
            "Invalid Azure workspace path"
        );
        std::fs::create_dir(workspace)?;
        let result = Self::control_directory(factory);
        match result {
            Ok(control) => Ok(Self {
                workspace: workspace.into(),
                control,
                retain: false,
                publication: false,
            }),
            Err(error) => {
                let _ = std::fs::remove_dir(workspace);
                Err(error)
            }
        }
    }

    pub(crate) fn fresh_publication(factory: &Factory) -> Result<Self> {
        let control = Self::control_directory(factory)?;
        let workspace = control.join("bare");
        if let Err(error) = std::fs::create_dir(&workspace) {
            let _ = std::fs::remove_dir_all(&control);
            return Err(error.into());
        }
        Ok(Self {
            workspace,
            control,
            retain: false,
            publication: true,
        })
    }

    pub(crate) fn bundle_path(&self) -> PathBuf {
        self.control.join("source.bundle")
    }

    fn control_directory(factory: &Factory) -> Result<PathBuf> {
        let path = factory
            .root
            .join(format!("azure-git-{}", uuid::Uuid::new_v4()));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path)?;
        if let Err(error) = std::fs::write(path.join("config"), "")
            .and_then(|_| std::fs::create_dir(path.join("empty")))
        {
            let _ = std::fs::remove_dir_all(&path);
            return Err(error.into());
        }
        Ok(path)
    }

    pub(crate) async fn git(
        &self,
        factory: &Factory,
        client: &AzureDevOps,
        args: &[&str],
        authenticated: bool,
    ) -> Result<String> {
        self.git_for_event(factory, client, args, authenticated, None)
            .await
    }

    pub(crate) async fn git_for_event(
        &self,
        factory: &Factory,
        client: &AzureDevOps,
        args: &[&str],
        authenticated: bool,
        event: Option<&crate::TriggerEvent>,
    ) -> Result<String> {
        ensure!(
            !authenticated
                || (matches!(args.first(), Some(&"clone" | &"fetch"))
                    || self.publication && args.first() == Some(&"push")),
            "Unauthorized Azure Git operation"
        );
        let settings = factory.store.public_settings()?;
        let mut command = Command::new(resolve_command(&settings.commands.git));
        command
            .env_clear()
            .args(args)
            .current_dir(&self.workspace)
            .kill_on_drop(true);
        for key in [
            "PATH",
            "SystemRoot",
            "WINDIR",
            "TMP",
            "TEMP",
            "TMPDIR",
            "LANG",
            "LC_ALL",
            "HOME",
            "USERPROFILE",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.control.join("config"))
            .env("GIT_CONFIG_SYSTEM", self.control.join("config"))
            .env("GIT_TEMPLATE_DIR", self.control.join("empty"))
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.workspace.parent().context("Invalid workspace")?,
            )
            .env("GIT_TERMINAL_PROMPT", "0");
        let mut config = vec![
            ("credential.helper".to_owned(), String::new()),
            ("http.followRedirects".into(), "false".into()),
            (
                "core.hooksPath".into(),
                self.control.join("empty").to_string_lossy().into_owned(),
            ),
            ("core.fsmonitor".into(), "false".into()),
            ("protocol.allow".into(), "never".into()),
            ("protocol.https.allow".into(), "always".into()),
        ];
        if self.publication && !authenticated && args.first() == Some(&"fetch") {
            config.push(("protocol.file.allow".into(), "always".into()));
        }
        let mut credential = None;
        if authenticated {
            let token = client.current_token()?;
            let org = client.organization();
            let encoded = base64_basic(&format!(":{token}"));
            config.push((
                format!("http.https://dev.azure.com/{org}/.extraheader"),
                format!("Authorization: Basic {encoded}"),
            ));
            credential = Some((token, encoded));
        }
        command.env("GIT_CONFIG_COUNT", config.len().to_string());
        for (index, (key, value)) in config.into_iter().enumerate() {
            command
                .env(format!("GIT_CONFIG_KEY_{index}"), key)
                .env(format!("GIT_CONFIG_VALUE_{index}"), value);
        }
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_SUSPENDED);
        if let Some(event) = event {
            client.validate_event_current(event)?;
        }
        crate::context::factory::infrastructure::rest_clients::azure_devops::review::ensure_credential_free(factory, args)?;
        let mut child = command.spawn().context("Cannot start Azure Git")?;
        let mut tree = ProcessTree::attach(&mut child)?;
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(120),
            child.wait_with_output(),
        )
        .await;
        tree.terminate();
        let output = output.context("Azure Git timed out")??;
        let redact = |bytes: &[u8]| {
            let mut text = String::from_utf8_lossy(bytes).into_owned();
            if let Some((token, encoded)) = &credential {
                text = text
                    .replace(token, "[REDACTED]")
                    .replace(encoded, "[REDACTED]");
            }
            factory.redact(&text)
        };
        ensure!(
            output.status.success(),
            "Azure Git failed: {}",
            redact(&output.stderr)
        );
        Ok(String::from_utf8_lossy(&output.stdout).trim().into())
    }

    pub(crate) fn finish_preparation(mut self) {
        self.retain = true;
    }
}

impl Drop for AzureGitDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.control);
        if !self.retain {
            let _ = std::fs::remove_dir_all(&self.workspace);
        }
    }
}
