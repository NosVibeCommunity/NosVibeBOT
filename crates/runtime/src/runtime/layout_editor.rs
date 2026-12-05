//! What the layout editor asks: a layout checked against an executable, a pattern looked up in one.

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

use super::{Runtime, find};
use crate::views::{LayoutCheck, LayoutProbed, LayoutReport, LayoutTarget};

impl Runtime {
    /// The executable a layout is to be checked against.
    fn layout_target(&self, target: LayoutTarget) -> Result<std::path::PathBuf> {
        match target {
            LayoutTarget::Client { client_id } => find(&self.state.lock().unwrap(), &client_id)?.executable(),
            LayoutTarget::File { path } => {
                let path = std::path::PathBuf::from(path.trim().trim_matches('"'));
                ensure!(path.is_file(), "{} is not a file on this machine", path.display());
                Ok(path)
            }
        }
    }

    /// Checks a layout against an executable, for the layout editor.
    pub async fn check_layout(&self, target: LayoutTarget, layout: Value) -> Result<LayoutReport> {
        let executable = self.layout_target(target)?;
        let layouts = self.layouts.clone();
        let (game_version, report) = tokio::task::spawn_blocking({
            let executable = executable.clone();
            move || (layouts.version_of(&executable), nosvibebot_clients::check_layout(&executable, &layout.to_string()))
        })
        .await?;
        if let Some(error) = report.get("error").and_then(Value::as_str) {
            bail!("{error}");
        }
        let checks: Vec<LayoutCheck> =
            serde_json::from_value(report.get("checks").cloned().unwrap_or_default()).context("malformed check report")?;
        Ok(LayoutReport {
            executable: executable.display().to_string(),
            game_version,
            ok: report.get("ok").and_then(Value::as_bool).unwrap_or(false),
            checks,
        })
    }

    /// Looks a pattern or a class name up in an executable, to help write a layout; see
    /// apps/dll/src/peek/peek.hpp for `probe`.
    pub async fn probe_layout(&self, target: LayoutTarget, probe: Value) -> Result<LayoutProbed> {
        let executable = self.layout_target(target)?;
        let layouts = self.layouts.clone();
        let (game_version, result) = tokio::task::spawn_blocking(move || {
            (layouts.version_of(&executable), nosvibebot_clients::probe(&executable, &probe.to_string()))
        })
        .await?;
        Ok(LayoutProbed { game_version, result })
    }
}
