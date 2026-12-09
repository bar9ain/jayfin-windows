//! Chạy việc blocking (HTTP) trong thread nền, trả kết quả về UI qua channel.

use std::sync::mpsc::{Receiver, channel};

use eframe::egui;

pub struct Task<T> {
    rx: Receiver<Result<T, String>>,
}

impl<T: Send + 'static> Task<T> {
    pub fn spawn(
        ctx: &egui::Context,
        job: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        Self { rx }
    }

    /// `Some` đúng một lần khi việc xong.
    pub fn poll(&self) -> Option<Result<T, String>> {
        self.rx.try_recv().ok()
    }
}

/// Tiện ích: poll một `Option<Task<T>>`, tự xoá khi xong.
pub fn take<T: Send + 'static>(slot: &mut Option<Task<T>>) -> Option<Result<T, String>> {
    let r = slot.as_ref()?.poll()?;
    *slot = None;
    Some(r)
}
