//! Background thread for everything slow (measurements, applying tweaks,
//! cleanup). The UI thread only sends jobs and receives results through
//! `slint::Weak::upgrade_in_event_loop`, so it never blocks.

use std::sync::mpsc::{self, Sender};

use opticore_core::metrics;
use opticore_core::os::OsInfo;
use opticore_core::sys::System;

use crate::ui::MainWindow;

pub enum Job {
    Analyze,
}

pub struct Worker {
    tx: Sender<Job>,
}

pub struct Context {
    pub system: System,
    pub os: Option<OsInfo>,
}

impl Worker {
    pub fn spawn(ui: slint::Weak<MainWindow>, ctx: Context) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("worker".into())
            .spawn(move || {
                for job in rx {
                    match job {
                        Job::Analyze => {
                            let report = metrics::collect(&ctx.system, ctx.os.clone(), None);
                            let _ = ui.upgrade_in_event_loop(move |ui| {
                                crate::overview::show(&ui, report)
                            });
                        }
                    }
                }
                tracing::debug!("worker stopped");
            })?;
        Ok(Self { tx })
    }

    pub fn send(&self, job: Job) {
        if self.tx.send(job).is_err() {
            tracing::error!("worker thread is gone");
        }
    }
}
