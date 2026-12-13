//! In-app log console: audio-device errors and startup diagnostics, collected from
//! `opendembow_core::log_bus` (published by the engine and the metronome, including from
//! the real-time audio callback). Hidden by default; toggle with View > Log console,
//! F2, or the "Logs" button in the status bar (which shows a count of new lines).
//! Shown in release builds too: audio failures depend on the user's hardware, and
//! this is the only diagnostics surface available when the app is launched from a
//! desktop icon with no terminal attached.

use crate::App;
use crate::theme::*;
use eframe::egui::{self, RichText};

impl App {
    /// Drains the core log bus into the console history. Returns true if new lines arrived.
    pub fn poll_logs(&mut self) -> bool {
        let new = crate::log_bus::drain();
        if new.is_empty() {
            return false;
        }
        if !self.show_logs {
            self.log_unread += new.len();
        }
        self.logs.extend(new);
        let excess = self.logs.len().saturating_sub(1000);
        if excess > 0 {
            self.logs.drain(..excess);
        }
        true
    }

    pub fn ui_log_console(&mut self, ui: &mut egui::Ui) {
        if self.show_logs {
            self.log_unread = 0;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Log console").strong().size(13.0));
            ui.label(
                RichText::new(format!("{} lines", self.logs.len()))
                    .color(GREY)
                    .size(12.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    self.show_logs = false;
                }
                if ui.small_button("Clear").clicked() {
                    self.logs.clear();
                    self.log_unread = 0;
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.logs.is_empty() {
                    ui.label(
                        RichText::new(
                            "No log entries yet. Audio errors and device info appear here.",
                        )
                        .color(GREY)
                        .size(12.0),
                    );
                }
                for line in &self.logs {
                    let col = if line.to_lowercase().contains("error") {
                        RED
                    } else {
                        INK
                    };
                    ui.label(RichText::new(line).monospace().size(12.0).color(col));
                }
            });
    }
}
