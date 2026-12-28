//! Embedded PWA Web Client static assets served under `/web`.
//! Single source of truth lives in `../../client-web/`.

const WEB_INDEX_HTML: &[u8] = include_bytes!("../../client-web/index.html");
const WEB_STYLE_CSS: &[u8] = include_bytes!("../../client-web/style.css");
const WEB_APP_JS: &[u8] = include_bytes!("../../client-web/app.js");
const WEB_CRYPTO_JS: &[u8] = include_bytes!("../../client-web/crypto.js");
const WEB_PROTOCOL_JS: &[u8] = include_bytes!("../../client-web/protocol.js");
const WEB_SHORTCUTS_JS: &[u8] = include_bytes!("../../client-web/shortcuts.js");
const WEB_MANIFEST_JSON: &[u8] = include_bytes!("../../client-web/manifest.json");
const WEB_ICON_SVG: &[u8] = include_bytes!("../../client-web/icon.svg");
const WEB_APPLE_TOUCH_ICON: &[u8] = include_bytes!("../../client-web/apple-touch-icon.png");

pub fn lookup_web_asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    match path {
        "/" | "/web" | "/web/" | "/web/index.html" => {
            Some(("text/html; charset=utf-8", WEB_INDEX_HTML))
        }
        "/web/style.css" => Some(("text/css; charset=utf-8", WEB_STYLE_CSS)),
        "/web/app.js" => Some(("application/javascript; charset=utf-8", WEB_APP_JS)),
        "/web/crypto.js" => Some(("application/javascript; charset=utf-8", WEB_CRYPTO_JS)),
        "/web/protocol.js" => Some(("application/javascript; charset=utf-8", WEB_PROTOCOL_JS)),
        "/web/shortcuts.js" => Some(("application/javascript; charset=utf-8", WEB_SHORTCUTS_JS)),
        "/web/manifest.json" => Some(("application/manifest+json; charset=utf-8", WEB_MANIFEST_JSON)),
        "/web/icon.svg" => Some(("image/svg+xml", WEB_ICON_SVG)),
        "/web/apple-touch-icon.png" => Some(("image/png", WEB_APPLE_TOUCH_ICON)),
        _ => None,
    }
}
