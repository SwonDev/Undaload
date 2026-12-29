use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, trace};

use crate::Error;

/// Spawns a future with tracing instrumentation.
#[track_caller]
pub fn spawn(
    span: tracing::Span,
    fut: impl std::future::Future<Output = crate::Result<()>> + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    let fut = async move {
        trace!("started");
        // Undaload: without waking up every five seconds to say that it is still running.
        match fut.await {
            Ok(_) => {
                trace!("finished");
            }
            Err(e) => {
                if matches!(&e, Error::TaskCancelled) {
                    trace!("task cancelled")
                } else {
                    debug!("finished with error: {:#}", e)
                }
            }
        }
    }
    .instrument(span);
    tokio::task::spawn(fut)
}

#[track_caller]
pub fn spawn_with_cancel(
    span: tracing::Span,
    cancellation_token: CancellationToken,
    fut: impl std::future::Future<Output = crate::Result<()>> + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    spawn(span, async move {
        tokio::select! {
            _ = cancellation_token.cancelled() => {
                Err(Error::TaskCancelled)
            },
            r = fut => r
        }
    })
}
