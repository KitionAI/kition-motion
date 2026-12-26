//! A panic inside a job (a bug, never an expected error) ends the job with an error that says at
//! which frame and why, wherever it happened: the frames render on other threads, and whoever waits
//! for the export must hear that it stopped. Where a panic cannot be caught (a browser's engine) the
//! engine itself stops, which its page sees.

use std::any::Any;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::task::Poll;

use crate::{ExportError, Result};

fn said(payload: &(dyn Any + Send)) -> String {
    let text = payload.downcast_ref::<String>().cloned().or_else(|| payload.downcast_ref::<&str>().map(|text| (*text).to_owned()));
    text.unwrap_or_else(|| "unknown error".to_owned())
}

/// `draw`, a panic inside it raised again with `at` (which frame) before its message: [`told`]
/// hears it where the job is driven.
pub(crate) fn naming<T>(at: impl FnOnce() -> String, draw: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(draw)).unwrap_or_else(|payload| resume_unwind(Box::new(format!("{}: {}", at(), said(&*payload)))))
}

/// `job`, a panic inside it answered as [`ExportError::Internal`]; it is not driven again.
pub(crate) async fn told<T>(job: impl Future<Output = Result<T>>) -> Result<T> {
    let mut job = std::pin::pin!(job);
    std::future::poll_fn(|cx| {
        catch_unwind(AssertUnwindSafe(|| job.as_mut().poll(cx))).unwrap_or_else(|payload| Poll::Ready(Err(ExportError::Internal(said(&*payload)))))
    })
    .await
}
