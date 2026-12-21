//! The assistant's own browser window (the pilot): a page the assistant opens, reads and acts on through the browser's
//! checks, with each step reported to the interface.

use crate::browser::{self, Notice, Window};
use anyhow::{Result, anyhow, bail};
use cascade_cli::browser::Initiator;
use cascade_cli::se::filters::Resource;
use cascade_cli::tools::page::{Pending, Surface};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, Url};

const LABEL: &str = "pilot";
const REPLY_TIMEOUT: Duration = Duration::from_secs(20);

pub struct Pilot {
    app: AppHandle,
}

pub fn install(app: &AppHandle) {
    cascade_cli::tools::page::install(Arc::new(Pilot { app: app.clone() }));
}

impl Pilot {
    fn window(&self) -> Result<tauri::Webview> {
        self.app
            .get_webview(LABEL)
            .ok_or_else(|| anyhow!("the assistant's browser is closed; call browser_open to start again"))
    }

    fn open(&self, url: &str) -> Result<()> {
        let workspace = crate::turns::workspace()?;
        let target = browser::resolve_as(&workspace, url, None, Resource::Document, false, Initiator::Assistant)
            .map_err(|reason| anyhow!("{url} is blocked: {reason}"))?;
        let target = Url::parse(&target)?;
        if let Some(window) = self.app.get_webview(LABEL) {
            window.navigate(target)?;
            let _ = self.app.emit(crate::browser::DOCK_EVENT, serde_json::json!({ "label": LABEL, "url": window.url().map(|u| u.to_string()).unwrap_or_default(), "loading": true, "reveal": true }));
            return Ok(());
        }
        if self.app.get_window("main").is_some() {
            browser::dock(&self.app, workspace, LABEL, target.clone(), true, Initiator::Assistant)
                .map_err(|e| anyhow!(e))?;
            let _ = self.app.emit(
                crate::browser::DOCK_EVENT,
                serde_json::json!({ "label": LABEL, "url": target.to_string(), "loading": true, "reveal": true }),
            );
            return Ok(());
        }
        browser::build(
            &self.app,
            workspace,
            Window {
                label: LABEL.into(),
                title: "Cascade Browser · assistant",
                start: target,
                private: true,
                local_pages: false,
                initiator: Initiator::Assistant,
            },
        )
        .map_err(|e| anyhow!(e))?;
        Ok(())
    }

    async fn reply(receiver: tokio::sync::oneshot::Receiver<Result<String>>) -> Result<String> {
        match tokio::time::timeout(REPLY_TIMEOUT, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => bail!("the browser window closed before answering"),
            Err(_) => bail!("the page did not answer within {} s", REPLY_TIMEOUT.as_secs()),
        }
    }
}

impl Surface for Pilot {
    fn navigate<'a>(&'a self, url: &'a str) -> Pending<'a, ()> {
        Box::pin(async move { self.open(url) })
    }

    fn script<'a>(&'a self, source: String) -> Pending<'a, Value> {
        Box::pin(async move {
            let window = self.window()?;
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let slot = std::sync::Mutex::new(Some(sender));
            window
                .eval_with_callback(source, move |json| {
                    if let Some(sender) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        let _ = sender.send(Ok(json));
                    }
                })
                .map_err(|e| anyhow!("the page script could not start: {e}"))?;
            let text = Self::reply(receiver).await?;
            Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
        })
    }

    fn reveal(&self, reason: &str) {
        let Ok(window) = self.window() else { return };
        let host = window.window();
        #[cfg(desktop)]
        let _ = host.unminimize();
        let _ = host.set_focus();
        let url = window.url().map(|u| u.to_string()).unwrap_or_default();
        let _ = self
            .app
            .emit(browser::BROWSER_EVENT, Notice::Verification { window: LABEL.into(), url, check: reason.into() });
    }
}
