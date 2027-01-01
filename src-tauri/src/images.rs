use crate::store::Store;
use std::{fs::File, io::Read};
use tauri::{
    Url,
    http::{Response, Uri},
    utils::mime_type::MimeType,
};

const MAX_BYTES: u64 = 32 * 1024 * 1024;

fn read_image(store: &Store, uri: &Uri) -> Option<(String, Vec<u8>)> {
    let url = Url::parse(&uri.to_string()).ok()?;
    let turn = url.path().strip_prefix('/')?;
    let (_, source) = url.query_pairs().find(|(key, _)| key == "path")?;
    let path = store.turn_path(turn, &source).ok()?;
    let metadata = path.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let mime = MimeType::parse(&bytes, path.to_str()?);
    if bytes.len() as u64 > MAX_BYTES || !mime.starts_with("image/") {
        return None;
    }
    Some((mime, bytes))
}

pub fn response(store: &Store, uri: &Uri) -> Response<Vec<u8>> {
    let Some((mime, bytes)) = read_image(store, uri) else {
        return Response::builder().status(404).body(Vec::new()).unwrap();
    };
    Response::builder()
        .header("Content-Type", mime)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .header(
            "Content-Security-Policy",
            "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:",
        )
        .body(bytes)
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{Agent, Request};
    use std::fs;
    use uuid::Uuid;

    const PNG: &[u8] = include_bytes!("../icons/32x32.png");

    #[test]
    fn images_are_scoped_to_the_turn_and_its_folder() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let store = Store::open(root.join("app")).unwrap();
        let project = root.join("project");
        fs::create_dir(&project).unwrap();
        store.add_project(project.to_str().unwrap()).unwrap();
        let attached = root.join("attached.png");
        let outside = root.join("outside.png");
        fs::write(&attached, PNG).unwrap();
        fs::write(&outside, PNG).unwrap();
        let req = Request {
            replaces: None,
            chat: Uuid::new_v4().to_string(),
            turn: Uuid::new_v4().to_string(),
            agent: Agent::Codex,
            project: Some(project.to_string_lossy().into()),
            prompt: "Show me an image".into(),
            system_prompt: None,
            badges: vec![],
            files: vec![attached.to_string_lossy().into()],
            model: "".into(),
            effort: "".into(),
            permission: Default::default(),
        };
        store.begin(&req).unwrap();
        let load = |path: &str| {
            let mut url = Url::parse(&format!("chat-image://localhost/{}", req.turn)).unwrap();
            url.query_pairs_mut().append_pair("path", path);
            response(&store, &url.as_str().parse().unwrap())
        };
        let file = project.join("a + b.png");
        fs::write(&file, PNG).unwrap();
        let image = load("a + b.png");
        assert_eq!(image.headers()["Content-Type"], "image/png");
        assert_eq!(image.body(), PNG);
        assert_eq!(load(file.to_str().unwrap()).status(), 200);
        assert_eq!(load(attached.to_str().unwrap()).status(), 200);
        assert_eq!(load(outside.to_str().unwrap()).status(), 404);
        assert_eq!(load("../outside.png").status(), 404);
        assert_eq!(load("missing.png").status(), 404);
        fs::write(project.join("invalid.png"), "not an image").unwrap();
        assert_eq!(load("invalid.png").status(), 404);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, project.join("alias.png")).unwrap();
            assert_eq!(load("alias.png").status(), 404);
        }
    }
}
