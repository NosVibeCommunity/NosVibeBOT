//! What the bot and the macros need of a game client: a way to call its DLL.

use futures_util::future::BoxFuture;
use serde_json::Value;

use crate::{CallFailure, Session, api::Method};

/// A way to call the DLL of one game client: its [`Session`], or a fake one in tests.
pub trait GameLink: Send + Sync {
    fn call_raw(&self, method: &'static str, params: Value) -> BoxFuture<'_, Result<Value, CallFailure>>;
}

impl GameLink for Session {
    fn call_raw(&self, method: &'static str, params: Value) -> BoxFuture<'_, Result<Value, CallFailure>> {
        Box::pin(Session::call_raw(self, method, params))
    }
}

/// Calls a method of the DLL, as [`Session::call`] does.
pub async fn call<M: Method>(link: &dyn GameLink, params: M::Params) -> Result<M::Output, CallFailure> {
    let params = serde_json::to_value(params).map_err(CallFailure::Malformed)?;
    let result = link.call_raw(M::NAME, params).await?;
    serde_json::from_value(result).map_err(CallFailure::Malformed)
}
