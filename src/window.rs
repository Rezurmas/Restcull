//! Native window (WebView2 on Windows) around the local server, so Restcull runs as a normal program: no console,
//! no browser tab, and a folder can be dropped on the window. Built with the default `window` feature;
//! `--no-window` (or `--no-browser`) keeps the old behaviour of serving only.
use std::{io::Write, net::TcpStream, path::PathBuf, time::Duration};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::WindowBuilder,
};
use wry::{DragDropEvent, NewWindowResponse, WebContext, WebViewBuilder};

/// The folder to add for a dropped path: a folder itself, or the folder of a dropped file.
pub fn folder_of(p: &std::path::Path) -> Option<PathBuf> {
    if p.is_dir() {
        Some(p.to_path_buf())
    } else {
        p.parent().map(|d| d.to_path_buf())
    }
}

/// Asks the running server to add and scan a folder (the same call the folder browser of the UI makes).
fn add_folder(port: u16, dir: &std::path::Path) {
    let body = serde_json::json!({ "path": dir.to_string_lossy() }).to_string();
    let req = format!(
        "POST /api/dirs HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    if let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) {
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = s.write_all(req.as_bytes());
        let _ = std::io::Read::read(&mut s, &mut [0u8; 256]);
    }
}

/// Runs the window until it is closed. Returns an error (so the caller can fall back to the browser) when the
/// window or the WebView2 runtime cannot be created.
pub fn run(port: u16, data_dir: PathBuf) -> Result<(), String> {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Restcull")
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(900.0, 600.0))
        .build(&event_loop)
        .map_err(|e| e.to_string())?;
    // the WebView2 profile lives next to the database, not next to the exe (which may be read-only)
    let mut ctx = WebContext::new(Some(data_dir.join("webview")));
    let _view = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(format!("http://127.0.0.1:{port}"))
        .with_navigation_handler(move |url| {
            // the exact origin only: port 4783 must not also allow 47831
            let origin = format!("http://127.0.0.1:{port}");
            let own = url.strip_prefix(&origin).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']));
            own || url.starts_with("about:") || url.starts_with("blob:")
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_drag_drop_handler(move |ev| {
            if let DragDropEvent::Drop { paths, .. } = ev {
                let dirs: Vec<PathBuf> = paths.iter().filter_map(|p| folder_of(p)).collect();
                std::thread::spawn(move || {
                    let mut seen: Vec<PathBuf> = Vec::new();
                    for d in dirs {
                        if !seen.contains(&d) {
                            add_folder(port, &d);
                            seen.push(d);
                        }
                    }
                });
            }
            true // the window handles the drop; the page never navigates to the dropped file
        })
        .build(&window)
        .map_err(|e| e.to_string())?;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            crate::xmp::flush(Duration::from_secs(3)); // marks changed in the last second are still waiting to be written
            *flow = ControlFlow::Exit;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::folder_of;

    #[test]
    fn a_dropped_file_adds_its_folder_and_a_folder_adds_itself() {
        let d = std::env::temp_dir().join("restcull-window-test");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a.jpg");
        std::fs::write(&f, b"x").unwrap();
        assert_eq!(folder_of(&d).unwrap(), d);
        assert_eq!(folder_of(&f).unwrap(), d);
        let _ = std::fs::remove_dir_all(&d);
    }
}
