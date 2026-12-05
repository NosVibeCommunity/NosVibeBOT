//! The images of the game (icons, map layouts), served to the UI as what they are: PNG
//! files, under a scheme of their own. The UI names one in the `src` of an `<img>`:
//!
//! ```text
//! gameimage://localhost/<client id>/<icon|map>/<id>
//! ```
//!
//! (which WebView2 spells `http://gameimage.localhost/...`). They are read from the game
//! files of the installation the client runs from; `-` stands for no client in particular.

use std::sync::Arc;

use nosvibebot_gamefiles::ImageRef;
use nosvibebot_runtime::Runtime;
use tauri::{
    Manager, UriSchemeContext, UriSchemeResponder, Wry,
    http::{Request, Response, StatusCode, header},
};

/// The scheme the images are served under.
pub const SCHEME: &str = "gameimage";

/// The origin of NosVibeBOT's own page in a release build, as WebView2 spells it.
const APP_ORIGIN: &str = "http://tauri.localhost";

/// Answers a request for an image of the game.
pub fn serve(context: UriSchemeContext<'_, Wry>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = context.app_handle();
    let runtime = app.state::<Arc<Runtime>>().inner().clone();
    let asked = parse(request.uri().path());
    // Served to NosVibeBOT's own page and no other: not to the page of a tool in a frame of
    // the window, which would learn from it which images there are, and their sizes
    // (docs/EMBEDDING.md). The window asks for every image with `crossorigin`, which names
    // its origin; a request that names none, or another, is refused.
    let dev = if tauri::is_dev() { app.config().build.dev_url.as_ref().map(|url| url.origin().ascii_serialization()) } else { None };
    let origin = request.headers().get(header::ORIGIN).and_then(|origin| origin.to_str().ok()).map(str::to_owned);
    let allowed = match origin {
        Some(origin) if origin == APP_ORIGIN || dev.as_deref() == Some(origin.as_str()) => origin,
        _ => {
            let refused = Response::builder().status(StatusCode::FORBIDDEN).body(Vec::new());
            if let Ok(refused) = refused {
                responder.respond(refused);
            }
            return;
        }
    };
    tauri::async_runtime::spawn(async move {
        let found = match asked {
            Some((client_id, image)) => runtime.image(&client_id, image).await.unwrap_or_else(|e| {
                tracing::warn!("cannot read {image:?} from the game files: {e:#}");
                None
            }),
            None => None,
        };
        // The page is of another origin, and reads the pixels of a map (which cells can be
        // walked on) and masks with it: both need to be allowed to.
        let response = Response::builder().header(header::VARY, "Origin").header(header::ACCESS_CONTROL_ALLOW_ORIGIN, allowed);
        let response = match found {
            // An image of the game never changes while NosVibeBOT runs.
            Some(png) => {
                response.header(header::CONTENT_TYPE, "image/png").header(header::CACHE_CONTROL, "max-age=86400, immutable").body(png)
            }
            None => response.status(StatusCode::NOT_FOUND).body(Vec::new()),
        };
        if let Ok(response) = response {
            responder.respond(response);
        }
    });
}

/// The client and the image a path names: `/<client id>/<icon|map>/<id>`.
fn parse(path: &str) -> Option<(String, ImageRef)> {
    let mut parts = path.trim_start_matches('/').split('/');
    let (client_id, kind, id) = (parts.next()?, parts.next()?, parts.next()?.parse().ok()?);
    if parts.next().is_some() {
        return None;
    }
    let image = match kind {
        "icon" => ImageRef::Icon { id },
        "map" => ImageRef::Map { id },
        _ => return None,
    };
    Some((client_id.to_owned(), image))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_names_a_client_and_an_image() {
        assert_eq!(parse("/1234-5/icon/8001"), Some(("1234-5".into(), ImageRef::Icon { id: 8001 })));
        assert_eq!(parse("/-/map/1"), Some(("-".into(), ImageRef::Map { id: 1 })));
        for bad in ["", "/", "/a/icon", "/a/icon/x", "/a/photo/1", "/a/icon/1/2"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
