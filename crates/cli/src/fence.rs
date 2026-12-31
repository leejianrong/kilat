// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The fence: before the agent captures the screen or acts on it, a companion window that listens on `GET /v1/fence`
//! is told to step aside (`capture`, `act`) and says so with `POST /v1/fence/ack`; afterwards it hears `clear`. With no
//! listener nothing waits, and a listener that never answers costs one timeout, so the fence can slow a step but never
//! stop one.

use std::time::Duration;

use kilat_core::{Computer, ComputerError, Frame, InputAction};
use tokio::sync::{broadcast, Notify};

pub struct Fence {
    tx: broadcast::Sender<&'static str>,
    pub ack: Notify,
    wait: Duration,
}

impl Default for Fence {
    fn default() -> Self {
        Fence::new(Duration::from_millis(300))
    }
}

impl Fence {
    pub fn new(wait: Duration) -> Fence {
        Fence {
            tx: broadcast::channel(8).0,
            ack: Notify::new(),
            wait,
        }
    }

    pub fn listen(&self) -> broadcast::Receiver<&'static str> {
        self.tx.subscribe()
    }

    /// Runs `f` with the companion window out of the way.
    pub async fn around<T>(
        &self,
        phase: &'static str,
        f: impl std::future::Future<Output = T>,
    ) -> T {
        if self.tx.receiver_count() == 0 {
            return f.await;
        }
        let acked = self.ack.notified();
        tokio::pin!(acked);
        acked.as_mut().enable();
        let _ = self.tx.send(phase);
        let _ = tokio::time::timeout(self.wait, acked).await;
        let out = f.await;
        let _ = self.tx.send("clear");
        out
    }
}

/// A computer whose every capture and action happens inside the fence.
pub struct Fenced<'a, C> {
    pub inner: C,
    pub fence: &'a Fence,
}

impl<C: Computer> Computer for Fenced<'_, C> {
    async fn capture(&mut self) -> Result<Frame, ComputerError> {
        self.fence.around("capture", self.inner.capture()).await
    }

    async fn perform(&mut self, action: &InputAction) -> Result<(), ComputerError> {
        self.fence.around("act", self.inner.perform(action)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn a_listener_is_told_and_answers_before_the_work_runs() {
        let fence = Arc::new(Fence::default());
        let mut heard = fence.listen();
        let f = fence.clone();
        let window = tokio::spawn(async move {
            let phase = heard.recv().await.unwrap();
            f.ack.notify_waiters(); // the window is out of the way
            (phase, heard.recv().await.unwrap())
        });
        let order = fence.around("capture", async { "ran" }).await;
        assert_eq!(order, "ran");
        assert_eq!(window.await.unwrap(), ("capture", "clear"));
    }

    #[tokio::test]
    async fn no_listener_means_no_wait_and_a_silent_one_costs_one_timeout() {
        let quick = Fence::new(Duration::from_secs(30));
        assert_eq!(quick.around("act", async { 1 }).await, 1); // would hang for 30 s if it waited
        let silent = Fence::new(Duration::from_millis(50));
        let _held = silent.listen();
        assert_eq!(silent.around("act", async { 2 }).await, 2);
    }
}
