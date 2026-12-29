//! Static console SPA server mounted at `/console` when `BP_CONSOLE_DIR` is set.
//!
//! Zero extra crates: reads files from the configured build directory with strict path
//! canonicalization (refusing traversal and escapes outside the directory), computes a
//! SHA-256 CSP over inline `<script>` tags in `index.html` at startup, and falls back to
//! `index.html` only for extensionless SPA routes under `/console`.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path as AxPath, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;

#[derive(Clone)]
struct ConsoleState {
    root: Arc<PathBuf>,
    csp: HeaderValue,
}

/// Mounts `GET /` (redirecting to `/console/`) and `GET /console` / `/console/{*path}`
/// serving the static SPA from `dir`.
pub fn mount(router: Router, dir: &Path) -> Router {
    let root = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let csp = HeaderValue::from_str(&build_csp(&root))
        .unwrap_or_else(|_| HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"));
    let state = ConsoleState {
        root: Arc::new(root),
        csp,
    };
    let console = Router::new()
        .route("/", get(|| async { Redirect::temporary("/console/") }))
        .route(
            "/console",
            get(|| async { Redirect::temporary("/console/") }),
        )
        .route("/console/", get(serve_index))
        .route("/console/{*path}", get(serve_asset))
        .with_state(state);
    router.merge(console)
}

async fn serve_index(State(state): State<ConsoleState>) -> Response {
    serve_file(&state, &state.root.join("index.html")).await
}

async fn serve_asset(State(state): State<ConsoleState>, AxPath(rel): AxPath<String>) -> Response {
    if let Some(candidate) = resolve_safe(&state.root, &rel)
        && candidate.is_file()
    {
        return serve_file(&state, &candidate).await;
    }
    // Missing asset with a file extension (e.g. `.js`, `.css`, `.png`) is a real 404;
    // client-side SPA routes (e.g. `/console/projects/shop`) receive `index.html`.
    let looks_like_asset = rel.rsplit('/').next().is_some_and(|seg| seg.contains('.'));
    if looks_like_asset {
        return with_security_headers(
            (StatusCode::NOT_FOUND, "not found").into_response(),
            &state.csp,
        );
    }
    serve_file(&state, &state.root.join("index.html")).await
}

fn resolve_safe(root: &Path, rel: &str) -> Option<PathBuf> {
    if rel.contains('\0') {
        return None;
    }
    let mut joined = root.to_path_buf();
    for component in Path::new(rel).components() {
        match component {
            Component::Normal(part) => joined.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let canonical = std::fs::canonicalize(&joined).ok()?;
    if canonical.starts_with(root) {
        Some(canonical)
    } else {
        None
    }
}

async fn serve_file(state: &ConsoleState, path: &Path) -> Response {
    let Ok(bytes) = tokio::fs::read(path).await else {
        return with_security_headers(
            (StatusCode::NOT_FOUND, "not found").into_response(),
            &state.csp,
        );
    };
    let mime = content_type(path);
    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    if path.extension().and_then(|e| e.to_str()) == Some("html") {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    } else if path.to_string_lossy().contains("/immutable/") {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    }
    with_security_headers(response, &state.csp)
}

fn with_security_headers(mut response: Response, csp: &HeaderValue) -> Response {
    let h = response.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, csp.clone());
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    response
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Computes strict CSP allowing `'self'` scripts plus SHA-256 hashes of inline
/// attribute-less `<script>` blocks in `index.html` (such as `SvelteKit`'s bootstrap).
pub fn build_csp(root: &Path) -> String {
    let mut hashes = String::new();
    if let Ok(html) = std::fs::read_to_string(root.join("index.html")) {
        let mut rest = html.as_str();
        while let Some(start) = rest.find("<script>") {
            let body = &rest[start + "<script>".len()..];
            let Some(end) = body.find("</script>") else {
                break;
            };
            let digest = sha256(&body.as_bytes()[..end]);
            hashes.push_str(" 'sha256-");
            hashes.push_str(&base64_std(&digest));
            hashes.push('\'');
            rest = &body[end + "</script>".len()..];
        }
    }
    format!(
        "default-src 'none'; script-src 'self'{hashes}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; base-uri 'none'; \
         form-action 'none'; frame-ancestors 'none'"
    )
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

fn sha256_compress(state: &mut [u32; 8], chunk: &[u8; 64]) {
    let mut schedule = [0_u32; 64];
    for (slot, word) in schedule.iter_mut().zip(chunk.as_chunks::<4>().0) {
        *slot = u32::from_be_bytes(*word);
    }
    for i in 16..64 {
        let s0 = schedule[i - 15].rotate_right(7)
            ^ schedule[i - 15].rotate_right(18)
            ^ (schedule[i - 15] >> 3);
        let s1 = schedule[i - 2].rotate_right(17)
            ^ schedule[i - 2].rotate_right(19)
            ^ (schedule[i - 2] >> 10);
        schedule[i] = schedule[i - 16]
            .wrapping_add(s0)
            .wrapping_add(schedule[i - 7])
            .wrapping_add(s1);
    }
    let [
        mut s0,
        mut s1,
        mut s2,
        mut s3,
        mut s4,
        mut s5,
        mut s6,
        mut s7,
    ] = *state;
    for (round_k, word) in SHA256_K.into_iter().zip(schedule) {
        let ep1 = s4.rotate_right(6) ^ s4.rotate_right(11) ^ s4.rotate_right(25);
        let ch = (s4 & s5) ^ ((!s4) & s6);
        let temp1 = s7
            .wrapping_add(ep1)
            .wrapping_add(ch)
            .wrapping_add(round_k)
            .wrapping_add(word);
        let ep0 = s0.rotate_right(2) ^ s0.rotate_right(13) ^ s0.rotate_right(22);
        let maj = (s0 & s1) ^ (s0 & s2) ^ (s1 & s2);
        let temp2 = ep0.wrapping_add(maj);
        s7 = s6;
        s6 = s5;
        s5 = s4;
        s4 = s3.wrapping_add(temp1);
        s3 = s2;
        s2 = s1;
        s1 = s0;
        s0 = temp1.wrapping_add(temp2);
    }
    for (slot, delta) in state.iter_mut().zip([s0, s1, s2, s3, s4, s5, s6, s7]) {
        *slot = slot.wrapping_add(delta);
    }
}

/// Pure-Rust FIPS 180-4 SHA-256 (avoids adding external crypto deps for CSP hashing).
fn sha256(input: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(input.len() + 72);
    msg.extend_from_slice(input);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        sha256_compress(&mut state, chunk);
    }
    let mut out = [0_u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn base64_std(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[((triple >> 18) & 0x3f) as usize]));
        out.push(char::from(TABLE[((triple >> 12) & 0x3f) as usize]));
        if chunk.len() > 1 {
            out.push(char::from(TABLE[((triple >> 6) & 0x3f) as usize]));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(char::from(TABLE[(triple & 0x3f) as usize]));
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{base64_std, sha256};

    #[test]
    fn sha256_and_base64_match_known_vectors() {
        // Standard NIST vector for "abc"
        let digest = sha256(b"abc");
        assert_eq!(
            base64_std(&digest),
            "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
        );
        let empty = sha256(b"");
        assert_eq!(
            base64_std(&empty),
            "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
        );
    }
}
