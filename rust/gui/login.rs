use super::*;
use gpui::{ClipboardItem, Task};
use ldfcl::account::LoginStep;

#[derive(Default)]
pub(super) struct Login {
    // Dropping the sender wakes the polling thread. Dropping the UI task also
    // discards any in-flight response before it can affect a later login.
    pending: Option<(std::sync::mpsc::Sender<()>, Task<()>)>,
    pub device: Option<(String, String)>,
    pub message: String,
}
impl Login {
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
}
impl Launcher {
    pub(super) fn start_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.login.pending() {
            return;
        }
        self.status.clear();
        self.login.message = "正在请求微软设备码…".into();
        let (stop, signal) = std::sync::mpsc::channel();
        let (tx, rx) = async_channel::unbounded();
        thread::spawn(move || {
            let result = ldfcl::account::login(signal, |step| tx.try_send(Ok(step)).is_ok());
            let _ = tx.try_send(Err(result));
        });
        let task = cx.spawn_in(window, async move |launcher, cx| {
            while let Ok(event) = rx.recv().await {
                let done = event.is_err();
                if launcher
                    .update_in(cx, move |this, _, cx| {
                        match event {
                            Ok(LoginStep::Device { code, url }) => {
                                cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                                cx.open_url(&url);
                                this.login.device = Some((code, url));
                                this.login.message =
                                    "设备码已复制，请在微软页面粘贴并登录。".into();
                            }
                            Ok(LoginStep::Verifying) => {
                                this.login.device = None;
                                this.login.message = "正在验证 Minecraft 账号…".into();
                            }
                            Err(result) => {
                                this.login = Default::default();
                                match result {
                                    Ok(a) => this.select_account(a),
                                    Err(e) => this.login.message = format!("{e:#}"),
                                }
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                    || done
                {
                    break;
                }
            }
        });
        self.login.pending = Some((stop, task));
        cx.notify();
    }
}
