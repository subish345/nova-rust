use gtk::prelude::*;
use std::cell::RefCell;
use webkit2gtk::WebViewExt;
thread_local! { static WINDOW:RefCell<Option<gtk::Window>>=const {RefCell::new(None)}; }

// Keep third-party content entirely outside the privileged Tauri webview.
pub fn show(id: &str) {
    WINDOW.with(|slot|{
        let old=slot.borrow_mut().take();
        if let Some(win)=old {win.close();}
        let win=gtk::Window::new(gtk::WindowType::Toplevel);
        win.set_title("YouTube · Nova");
        win.set_default_size(900,560);
        win.set_size_request(360,260);
        let view=webkit2gtk::WebView::new();
        view.load_html(&format!(r#"<!doctype html><html><body style="margin:0;background:black">
        <iframe title="YouTube" style="border:0;width:100%;height:100vh;display:block" allow="encrypted-media; fullscreen" src="https://www.youtube.com/embed/{id}?playsinline=1"></iframe></body></html>"#),Some("https://io.nova.music/"));
        win.add(&view);
        win.connect_destroy(|_|WINDOW.with(|s|{s.borrow_mut().take();}));
        win.show_all();
        win.present();
        *slot.borrow_mut()=Some(win);
    });
}
